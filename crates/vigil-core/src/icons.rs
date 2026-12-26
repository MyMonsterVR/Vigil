use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDIBits,
    HBITMAP,
};
use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::UI::Shell::{
    IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_ICONONLY,
};
use windows::core::{HSTRING, PWSTR};

use crate::handle::Handle;

const SIZE_PX: i32 = 40;

fn app_id(pid: u32) -> Option<String> {
    let process =
        Handle(unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?);
    let mut id = [0u16; 512];
    let mut length = id.len() as u32;
    unsafe { GetApplicationUserModelId(process.0, &mut length, Some(PWSTR(id.as_mut_ptr()))) }
        .is_ok()
        .then(|| String::from_utf16_lossy(&id[..(length as usize).saturating_sub(1)]))
}

fn pixels(bitmap: HBITMAP) -> Option<Vec<u8>> {
    let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: SIZE_PX,
            biHeight: -SIZE_PX,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut out = vec![0u8; (SIZE_PX * SIZE_PX * 4) as usize];
    let lines = unsafe {
        let screen = windows::Win32::Graphics::Gdi::CreateCompatibleDC(None);
        let lines = GetDIBits(
            screen,
            bitmap,
            0,
            SIZE_PX as u32,
            Some(out.as_mut_ptr().cast()),
            &mut info,
            DIB_RGB_COLORS,
        );
        _ = DeleteDC(screen);
        lines
    };
    if lines != SIZE_PX {
        return None;
    }
    for pixel in out.as_chunks_mut::<4>().0 {
        let [b, g, r, a] = *pixel;
        let straight = |c: u8| {
            (c as u32 * 255)
                .checked_div(a as u32)
                .map_or(0, |v| v.min(255) as u8)
        };
        *pixel = [straight(r), straight(g), straight(b), a];
    }
    out.iter().any(|v| *v != 0).then_some(out)
}

fn encode(pixels: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, SIZE_PX as u32, SIZE_PX as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header().ok()?.write_image_data(pixels).ok()?;
    Some(out)
}

fn draw(item: &str) -> Option<Vec<u8>> {
    unsafe {
        let factory: IShellItemImageFactory =
            SHCreateItemFromParsingName(&HSTRING::from(item), None).ok()?;
        let size = SIZE {
            cx: SIZE_PX,
            cy: SIZE_PX,
        };
        let bitmap = factory.GetImage(size, SIIGBF_ICONONLY).ok()?;
        let found = pixels(bitmap);
        _ = DeleteObject(bitmap.into());
        encode(&found?)
    }
}

pub fn of(path: &str, pid: Option<u32>) -> Option<Vec<u8>> {
    unsafe {
        let started = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let found = pid
            .and_then(app_id)
            .and_then(|id| draw(&format!("shell:AppsFolder\\{id}")))
            .or_else(|| draw(path));
        if started {
            CoUninitialize();
        }
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draws_the_icon_of_a_program() {
        let icon = of("C:\\Windows\\explorer.exe", None).unwrap();
        assert_eq!(&icon[1..4], b"PNG");
        assert!(icon.len() > 300);
        assert_eq!(of("C:\\nope\\missing.exe", None), None);
    }
}
