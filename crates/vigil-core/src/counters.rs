use windows::Win32::System::Performance::{
    PDH_CSTATUS_NEW_DATA, PDH_CSTATUS_VALID_DATA, PDH_FMT, PDH_FMT_COUNTERVALUE,
    PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY, PDH_MORE_DATA,
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
    PdhGetFormattedCounterValue, PdhOpenQueryW,
};
use windows::core::HSTRING;

const FORMAT: PDH_FMT = PDH_FMT(PDH_FMT_DOUBLE.0 | 0x8000);

pub struct Query {
    handle: PDH_HQUERY,
}

unsafe impl Send for Query {}

#[derive(Clone, Copy)]
pub struct Counter(PDH_HCOUNTER);

unsafe impl Send for Counter {}

impl Query {
    pub fn open() -> Option<Self> {
        let mut handle = PDH_HQUERY::default();
        (unsafe { PdhOpenQueryW(None, 0, &mut handle) } == 0).then_some(Self { handle })
    }

    pub fn add(&self, path: &str) -> Option<Counter> {
        let mut counter = PDH_HCOUNTER::default();
        let status =
            unsafe { PdhAddEnglishCounterW(self.handle, &HSTRING::from(path), 0, &mut counter) };
        (status == 0).then_some(Counter(counter))
    }

    pub fn collect(&self) {
        unsafe { PdhCollectQueryData(self.handle) };
    }
}

impl Drop for Query {
    fn drop(&mut self) {
        unsafe { PdhCloseQuery(self.handle) };
    }
}

fn valid(value: &PDH_FMT_COUNTERVALUE) -> Option<f64> {
    (value.CStatus == PDH_CSTATUS_VALID_DATA || value.CStatus == PDH_CSTATUS_NEW_DATA)
        .then_some(unsafe { value.Anonymous.doubleValue })
}

impl Counter {
    pub fn value(self) -> Option<f64> {
        let mut value = PDH_FMT_COUNTERVALUE::default();
        let status = unsafe { PdhGetFormattedCounterValue(self.0, FORMAT, None, &mut value) };
        if status == 0 { valid(&value) } else { None }
    }

    pub fn each(self, buffer: &mut Vec<u64>, mut visit: impl FnMut(&str, f64)) {
        let mut count = 0u32;
        for _ in 0..4 {
            let mut size = (buffer.len() * 8) as u32;
            let items =
                (size > 0).then(|| buffer.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>());
            let status = unsafe {
                PdhGetFormattedCounterArrayW(self.0, FORMAT, &mut size, &mut count, items)
            };
            if status == PDH_MORE_DATA {
                buffer.resize((size as usize).div_ceil(8) + 1024, 0);
                continue;
            }
            if status != 0 || items.is_none() {
                return;
            }
            let items = unsafe {
                std::slice::from_raw_parts(
                    buffer.as_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>(),
                    count as usize,
                )
            };
            for item in items {
                if let (Some(value), Ok(name)) =
                    (valid(&item.FmtValue), unsafe { item.szName.to_string() })
                {
                    visit(&name, value);
                }
            }
            return;
        }
    }
}
