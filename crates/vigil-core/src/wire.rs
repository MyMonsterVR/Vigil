use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Pipes::GetNamedPipeServerProcessId;

use crate::guard::Refusal;
use crate::privileged::{ProcOwner, ProcUse};
use crate::processes::ProcKey;
use crate::startup::{Entry, Impact};

pub const VERSION: u32 = 1;
pub const PIPE: &str = r"\\.\pipe\VigilHelper";
pub const SERVICE: &str = "VigilHelper";
pub const APP_EXE: &str = "vigil-app.exe";
pub const LAUNCHER_EXE: &str = "vigil-launcher.exe";
const LIMIT: usize = 8 * 1024 * 1024;
pub const PIPE_ACCESS: u32 = 0x0012_019B;
const SECURITY_IDENTIFICATION: u32 = 0x0001_0000;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Request {
    Hello { version: u32 },
    Stats,
    End(ProcKey),
    Suspend(ProcKey),
    Resume(ProcKey),
    RestartServices(ProcKey),
    ReplaceTaskManager(bool),
    CpuTemperature(bool),
    ClearCache,
    SwitchStartup { entry: Entry, on: bool },
    StartupImpact,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CpuSensor {
    #[default]
    Off,
    DriverMissing,
    Unsupported,
    On,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub replaces_task_manager: bool,
    pub cpu_sensor: CpuSensor,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Stats {
    pub at_ms: u64,
    pub uses: Vec<ProcUse>,
    pub owners: Vec<ProcOwner>,
    pub network: bool,
    pub cpu_temp: Option<f32>,
    pub cpu_watts: Option<f32>,
    pub status: Status,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Response {
    Hello { version: u32, status: Status },
    Stats(Box<Stats>),
    Status(Status),
    Impact(Vec<Impact>),
    Done,
    Refused(Refusal),
}

pub fn send(stream: &mut impl Write, value: &impl Serialize) -> io::Result<()> {
    let body = serde_json::to_vec(value)?;
    let mut frame = Vec::with_capacity(body.len() + 4);
    frame.extend((body.len() as u32).to_le_bytes());
    frame.extend(body);
    stream.write_all(&frame)
}

pub fn receive<T: DeserializeOwned>(stream: &mut impl Read) -> io::Result<T> {
    let mut size = [0u8; 4];
    stream.read_exact(&mut size)?;
    let size = u32::from_le_bytes(size) as usize;
    if size > LIMIT {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "message too large",
        ));
    }
    let mut body = vec![0; size];
    stream.read_exact(&mut body)?;
    Ok(serde_json::from_slice(&body)?)
}

pub struct Client {
    pipe: File,
    pub status: Status,
}

impl Client {
    pub fn connect() -> io::Result<Self> {
        let pipe = OpenOptions::new()
            .access_mode(PIPE_ACCESS)
            .security_qos_flags(SECURITY_IDENTIFICATION)
            .open(PIPE)?;
        let mut server = 0u32;
        unsafe { GetNamedPipeServerProcessId(HANDLE(pipe.as_raw_handle()), &mut server) }?;
        if crate::services::process_of(SERVICE) != Some(server) {
            return Err(io::Error::other(
                "the pipe does not belong to the Vigil helper",
            ));
        }
        let mut client = Self {
            pipe,
            status: Status::default(),
        };
        match client.ask(&Request::Hello { version: VERSION })? {
            Response::Hello { version, status } if version == VERSION => {
                client.status = status;
                Ok(client)
            }
            _ => Err(io::Error::other("the helper is a different version")),
        }
    }

    pub fn ask(&mut self, request: &Request) -> io::Result<Response> {
        send(&mut self.pipe, request)?;
        receive(&mut self.pipe)
    }
}

pub fn ask(request: &Request) -> Result<Response, Refusal> {
    let mut client =
        Client::connect().map_err(|_| Refusal::Failed("The admin helper is not running".into()))?;
    match client.ask(request) {
        Ok(Response::Refused(refusal)) => Err(refusal),
        Ok(response) => Ok(response),
        Err(e) => Err(Refusal::Failed(format!(
            "The admin helper stopped answering: {e}"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_round_trip_and_oversized_ones_are_rejected() {
        let request = Request::End(ProcKey {
            pid: 7,
            created: i64::MAX,
        });
        let mut buffer = Vec::new();
        send(&mut buffer, &request).unwrap();
        assert_eq!(receive::<Request>(&mut buffer.as_slice()).unwrap(), request);
        let huge = u32::MAX.to_le_bytes();
        assert!(receive::<Request>(&mut huge.as_slice()).is_err());
        assert!(receive::<Request>(&mut [1u8, 0].as_slice()).is_err());
    }

    #[test]
    fn refusals_survive_the_pipe() {
        for refusal in [Refusal::Critical, Refusal::Failed("why".into())] {
            let mut buffer = Vec::new();
            send(&mut buffer, &Response::Refused(refusal.clone())).unwrap();
            assert_eq!(
                receive::<Response>(&mut buffer.as_slice()).unwrap(),
                Response::Refused(refusal)
            );
        }
    }
}
