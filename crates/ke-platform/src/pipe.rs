use std::fs::{File, OpenOptions};
use std::os::windows::fs::OpenOptionsExt as _;
use std::os::windows::io::{AsRawHandle as _, FromRawHandle as _, OwnedHandle};
use std::time::{Duration, Instant};
use std::{io, thread};

use windows::Win32::Foundation::{HANDLE, HLOCAL, INVALID_HANDLE_VALUE, LocalFree};
use windows::Win32::Security::Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1};
use windows::Win32::Security::{
    GetKernelObjectSecurity, GetTokenInformation, OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR,
    SECURITY_ATTRIBUTES, TOKEN_QUERY, TokenUser,
};
use windows::Win32::Storage::FileSystem::{
    FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAGS_AND_ATTRIBUTES, PIPE_ACCESS_DUPLEX, SECURITY_IDENTIFICATION,
};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE,
    PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::core::{Error as WindowsError, HSTRING};

use crate::Result;
use crate::error::Context;

/// Windows' numbers for what isn't an error here: every end of the pipe is taken, the other program was faster than
/// `ConnectNamedPipe`, and it has even gone again.
const ERROR_PIPE_BUSY: i32 = 231;
const ERROR_PIPE_CONNECTED: i32 = 535;
const ERROR_NO_DATA: i32 = 232;

/// Bytes that Windows keeps for a program that hasn't read them yet.
const BUFFER: u32 = 1 << 16;

/// How long to try again while another program is just connecting.
const LONGEST_WAIT: Duration = Duration::from_secs(2);

/// A pipe with a name, through which other programs of the same Windows user on the same computer can connect.
///
/// Nobody else can open it: neither another user, nor a computer in the network.
#[derive(Debug)]
pub struct PipeListener {
    path: HSTRING,
    /// The user's security identifier.
    user: String,
    /// The end that the next program connects to.
    waiting: Option<OwnedHandle>,
}

impl PipeListener {
    /// Opens a pipe. `label` distinguishes the pipes of one user.
    ///
    /// # Errors
    ///
    /// Fails when a pipe with this label is open already.
    pub fn open(label: &str) -> Result<Self> {
        let user = current_user()?;
        let mut listener = Self { path: path(label, &user).into(), user, waiting: None };
        listener.waiting = Some(listener.create(FILE_FLAG_FIRST_PIPE_INSTANCE)?);
        Ok(listener)
    }

    /// Waits until a program connects, and gives this end of the connection.
    ///
    /// Reading ends when the other program closes its end. Don't read on one thread while another one writes: Windows does
    /// one after the other.
    ///
    /// # Errors
    ///
    /// Fails when Windows has no memory left for another pipe.
    pub fn accept(&mut self) -> Result<File> {
        loop {
            let pipe = match self.waiting.take() {
                Some(pipe) => pipe,
                None => self.create(FILE_FLAGS_AND_ATTRIBUTES(0))?,
            };
            // SAFETY: the handle is this program's end of a pipe, and it was opened for calls that wait.
            let connected = unsafe { ConnectNamedPipe(HANDLE(pipe.as_raw_handle()), None) };
            let reason = if connected.is_ok() { None } else { io::Error::last_os_error().raw_os_error() };
            match reason {
                None | Some(ERROR_PIPE_CONNECTED) => {}
                Some(ERROR_NO_DATA) => continue,
                Some(_) => connected.during("ConnectNamedPipe")?,
            }
            // Made now, so that the next program finds a pipe while this one is served.
            self.waiting = self.create(FILE_FLAGS_AND_ATTRIBUTES(0)).ok();
            return Ok(File::from(pipe));
        }
    }

    fn create(&self, first: FILE_FLAGS_AND_ATTRIBUTES) -> Result<OwnedHandle> {
        // The owner is named, too. Otherwise a pipe of an elevated program would belong to all administrators. P keeps
        // Windows from adding rights of its own.
        let rights = HSTRING::from(format!("O:{0}D:P(A;;GA;;;{0})", self.user));
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        // SAFETY: the text ends with a zero, and `descriptor` outlives the call.
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(&rights, SDDL_REVISION_1, &mut descriptor, None)
        }
        .during("ConvertStringSecurityDescriptorToSecurityDescriptorW")?;
        let attributes = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor.0,
            bInheritHandle: false.into(),
        };
        // SAFETY: the path ends with a zero, and the attributes and what they point to live until after the call.
        let pipe = unsafe {
            CreateNamedPipeW(
                &self.path,
                PIPE_ACCESS_DUPLEX | first,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                PIPE_UNLIMITED_INSTANCES,
                BUFFER,
                BUFFER,
                0,
                Some(&attributes),
            )
        };
        let result = if pipe == INVALID_HANDLE_VALUE { Err(WindowsError::from_thread()) } else { Ok(pipe) };
        // SAFETY: the function above allocated the descriptor for its caller, and nothing uses it any more.
        unsafe { LocalFree(Some(HLOCAL(descriptor.0))) };
        let pipe = result.during("CreateNamedPipeW")?;
        // SAFETY: the handle is new, and nobody else has it.
        Ok(unsafe { OwnedHandle::from_raw_handle(pipe.0) })
    }
}

/// Connects to the pipe that another program of the same Windows user has opened with [`PipeListener::open`].
///
/// # Errors
///
/// Fails with `NotFound` when there is no such pipe, and with `PermissionDenied` when somebody else has taken its name.
pub fn connect_pipe(label: &str) -> io::Result<File> {
    let user = current_user().map_err(io::Error::other)?;
    let path = path(label, &user);
    let start = Instant::now();
    let pipe = loop {
        // The other program may learn who connects, but not act in that user's name.
        let pipe = OpenOptions::new().read(true).write(true).security_qos_flags(SECURITY_IDENTIFICATION.0).open(&path);
        match pipe {
            Err(error) if error.raw_os_error() == Some(ERROR_PIPE_BUSY) && start.elapsed() < LONGEST_WAIT => {
                thread::sleep(Duration::from_millis(10));
            }
            pipe => break pipe?,
        }
    };
    if owner(&pipe).map_err(io::Error::other)? != user {
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, "the pipe belongs to another Windows user"));
    }
    Ok(pipe)
}

/// The path of a pipe. It names the user, because several can be logged in at once.
fn path(label: &str, user: &str) -> String {
    format!(r"\\.\pipe\kotor-remaster.{label}.{user}")
}

/// The security identifier of the Windows user who runs this program, such as `S-1-5-21-1-2-3-1001`.
fn current_user() -> Result<String> {
    let mut token = HANDLE::default();
    // SAFETY: the first handle stands for this program, and `token` outlives the call.
    unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) }.during("OpenProcessToken")?;
    // SAFETY: the handle is new, and nobody else has it.
    let token = unsafe { OwnedHandle::from_raw_handle(token.0) };
    // A pointer, flags and behind them the identifier it points to.
    let mut user = Block::default();
    let mut length = 0;
    // SAFETY: the pointer and the size describe `user`, which has the alignment of a pointer.
    unsafe {
        let token = HANDLE(token.as_raw_handle());
        GetTokenInformation(token, TokenUser, Some(user.0.as_mut_ptr().cast()), Block::SIZE, &mut length)
    }
    .during("GetTokenInformation")?;
    let pointer = usize::from_ne_bytes(*user.0.first_chunk().expect("the block is longer"));
    Ok(identifier(&user.0[pointer - user.0.as_ptr().addr()..]))
}

/// The security identifier of the user to whom a pipe belongs.
fn owner(pipe: &File) -> Result<String> {
    // Four bytes of flags, and the position of the owner's identifier.
    let mut descriptor = Block::default();
    let mut length = 0;
    // SAFETY: the pointer and the size describe `descriptor`.
    unsafe {
        let pipe = HANDLE(pipe.as_raw_handle());
        let block = Some(PSECURITY_DESCRIPTOR(descriptor.0.as_mut_ptr().cast()));
        GetKernelObjectSecurity(pipe, OWNER_SECURITY_INFORMATION.0, block, Block::SIZE, &mut length)
    }
    .during("GetKernelObjectSecurity")?;
    let [_, _, _, _, a, b, c, d, ..] = descriptor.0;
    Ok(identifier(&descriptor.0[u32::from_le_bytes([a, b, c, d]) as usize..]))
}

/// Memory for a small structure of Windows with a security identifier in it, which takes 68 bytes at most.
#[repr(align(8))]
struct Block([u8; 128]);

impl Block {
    const SIZE: u32 = size_of::<Self>() as u32;
}

impl Default for Block {
    fn default() -> Self {
        Self([0; 128])
    }
}

/// The security identifier at the start of `bytes` as text.
///
/// One byte for the version, one for the count of numbers at the end, six for the authority with the highest first, and
/// the numbers.
fn identifier(bytes: &[u8]) -> String {
    let (head, numbers) = bytes.split_at(8);
    let authority = head[2..].iter().fold(0_u64, |number, byte| number << 8 | u64::from(*byte));
    let numbers = numbers.as_chunks::<4>().0.iter().take(head[1].into()).map(|number| u32::from_le_bytes(*number));
    numbers.fold(format!("S-{}-{authority}", head[0]), |text, number| format!("{text}-{number}"))
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead as _, BufReader, Read as _, Write as _};

    use windows::Win32::Security::{ImpersonateAnonymousToken, RevertToSelf};
    use windows::Win32::System::Threading::GetCurrentThread;

    use super::*;

    fn label(test: &str) -> String {
        format!("test-{}-{test}", std::process::id())
    }

    #[test]
    fn programs_connect_and_talk() {
        let label = label("talk");
        let mut listener = PipeListener::open(&label).expect("the name is free");
        let server = thread::spawn(move || {
            for _ in 0..3 {
                let mut pipe = BufReader::new(listener.accept().expect("somebody connects"));
                let mut line = String::new();
                while pipe.read_line(&mut line).expect("the end isn't an error") > 0 {
                    pipe.get_mut().write_all(line.to_uppercase().as_bytes()).expect("the other end reads");
                    line.clear();
                }
            }
        });
        for text in ["one\n", "two\n"] {
            let mut pipe = BufReader::new(connect_pipe(&label).expect("somebody listens"));
            for _ in 0..2 {
                pipe.get_mut().write_all(text.as_bytes()).expect("the other end reads");
                let mut answer = String::new();
                pipe.read_line(&mut answer).expect("the other end answers");
                assert_eq!(answer, text.to_uppercase());
            }
        }
        // More than the buffer holds.
        let mut pipe = connect_pipe(&label).expect("somebody listens");
        let long = "x".repeat(300_000) + "\n";
        pipe.write_all(long.as_bytes()).expect("the other end reads");
        let mut answer = vec![0; long.len()];
        pipe.read_exact(&mut answer).expect("the other end answers");
        assert_eq!(answer, long.to_uppercase().as_bytes());
        drop(pipe);
        server.join().expect("no mistake at the other end");
    }

    #[test]
    fn a_name_belongs_to_one_program() {
        let label = label("name");
        let first = PipeListener::open(&label).expect("the name is free");
        assert!(PipeListener::open(&label).is_err(), "it is taken");
        drop(first);
        PipeListener::open(&label).expect("it is free again");
        assert_eq!(connect_pipe(&label).expect_err("nobody listens").kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn nobody_else_can_open_it() {
        let label = label("rights");
        let _listener = PipeListener::open(&label).expect("the name is free");
        let path = path(&label, &current_user().expect("there is a user"));
        // SAFETY: the handle stands for this thread, which takes its own identity back below.
        unsafe { ImpersonateAnonymousToken(GetCurrentThread()) }.expect("everybody may be nobody");
        let read = OpenOptions::new().read(true).open(&path);
        let write = OpenOptions::new().write(true).open(&path);
        // SAFETY: always allowed.
        unsafe { RevertToSelf() }.expect("this thread is who it was");
        assert_eq!(read.expect_err("a stranger").kind(), io::ErrorKind::PermissionDenied);
        assert_eq!(write.expect_err("a stranger").kind(), io::ErrorKind::PermissionDenied);
        connect_pipe(&label).expect("the user may");
    }
}
