//! The links that open Xovê from the browser, as in `xove://`. Windows starts a new Xovê for each one, and that one
//! hands it to the Xovê that's already open.
//!
//! What's in a link is only passed on here. The core decides what it's worth.
use std::{
    env,
    fs::OpenOptions,
    io::{self, Write},
    os::windows::fs::OpenOptionsExt,
    path::Path,
    thread::sleep,
    time::Duration,
};
use tokio::{
    io::AsyncReadExt,
    net::windows::named_pipe::{NamedPipeServer, ServerOptions},
    time::timeout,
};
use windows_sys::Win32::{
    Foundation::ERROR_PIPE_BUSY,
    Storage::FileSystem::SECURITY_IDENTIFICATION,
    System::{
        Registry::{HKEY_CURRENT_USER, REG_SZ, RegSetKeyValueW},
        RemoteDesktop::ProcessIdToSessionId,
        Threading::GetCurrentProcessId,
    },
};

/// Says that what follows is the API's address and a link.
const LINK: &str = "--link";
/// Ours are far shorter.
const LONGEST: usize = 2048;
/// How long whoever calls has to say it.
const PATIENCE: Duration = Duration::from_secs(2);
const TRIES: u32 = 20;

/// The Xovê that Windows started for a link.
pub struct Opened {
    /// The API of the Xovê that registered the link.
    pub api: String,
    pub link: String,
}

/// What a new Xovê is started with, for a link that came while this one couldn't follow it.
pub fn handed(api: &str, link: &str) -> [String; 3] {
    [LINK, api, link].map(str::to_owned)
}

pub fn opened() -> Option<Opened> {
    // Whoever can choose these can already open any program as this person.
    // nosemgrep: rust.lang.security.args.args
    read(env::args().skip(1))
}

fn read(mut given: impl Iterator<Item = String>) -> Option<Opened> {
    if given.next()? != LINK {
        return None;
    }
    let api = given.next()?;
    let link = given.next().unwrap_or_default();
    // More than one: a link that tried to be something else.
    let link = if given.next().is_some() {
        String::new()
    } else {
        link
    };
    Some(Opened { api, link })
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// Tells Windows, for this person only, that this program opens the links of this name.
pub fn register(scheme: &str, program: &Path, api: &str) -> io::Result<()> {
    let key = format!(r"Software\Classes\{scheme}");
    let program = program.display();
    let command = format!(r#""{program}" {LINK} "{api}" "%1""#);
    write(&key, "", "URL:Xovê")?;
    write(&key, "URL Protocol", "")?;
    write(&format!(r"{key}\DefaultIcon"), "", &format!(r#""{program}",0"#))?;
    write(&format!(r"{key}\shell\open\command"), "", &command)
}

fn write(key: &str, name: &str, value: &str) -> io::Result<()> {
    let (key, name, value) = (wide(key), wide(name), wide(value));
    // SAFETY: texts that end in 0, alive during the call, and the value's own size in bytes.
    let error = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            REG_SZ,
            value.as_ptr().cast(),
            size_of_val(value.as_slice()) as u32,
        )
    };
    if error == 0 {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(error as i32))
    }
}

/// Another person signed in to this PC has one of their own.
fn pipe(name: &str) -> String {
    let mut session = 0;
    // SAFETY: a number of ours to write in.
    unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut session) };
    format!(r"\\.\pipe\Xove {session} {}", name.replace('\\', " "))
}

/// Gives the link to the open Xovê of this name.
pub fn hand_over(name: &str, link: &str) -> io::Result<()> {
    let mut tries = 0;
    let mut pipe = loop {
        // Whoever is at the other end learns nothing about this person but the link.
        let opened = OpenOptions::new()
            .write(true)
            .security_qos_flags(SECURITY_IDENTIFICATION)
            .open(pipe(name));
        match opened {
            Ok(pipe) => break pipe,
            // Someone else is talking to it, or it has just opened and isn't listening yet.
            Err(error)
                if tries < TRIES
                    && (error.raw_os_error() == Some(ERROR_PIPE_BUSY as i32)
                        || error.kind() == io::ErrorKind::NotFound) =>
            {
                tries += 1;
                sleep(Duration::from_millis(100));
            }
            Err(error) => return Err(error),
        }
    };
    pipe.write_all(link.as_bytes())
}

/// Calls `given` with each link handed over, until it's dropped. Only programs of this PC can call, and only this
/// person's can write.
pub async fn listen(name: String, given: impl Fn(String)) -> io::Result<()> {
    let pipe = pipe(&name);
    let open = |first: bool| {
        ServerOptions::new()
            .access_outbound(false)
            .first_pipe_instance(first)
            .reject_remote_clients(true)
            .create(&pipe)
    };
    let mut door = made(|| open(true)).await?;
    loop {
        if door.connect().await.is_err() {
            door = made(|| open(false)).await?;
            continue;
        }
        let caller = door;
        // Before this one is heard, so there's always one to call.
        door = made(|| open(false)).await?;
        if let Ok(Some(link)) = timeout(PATIENCE, hear(caller)).await {
            given(link);
        }
    }
}

/// A Xovê that's still closing holds the name for a moment.
async fn made(open: impl Fn() -> io::Result<NamedPipeServer>) -> io::Result<NamedPipeServer> {
    for _ in 0..TRIES {
        if let Ok(door) = open() {
            return Ok(door);
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    open()
}

async fn hear(caller: NamedPipeServer) -> Option<String> {
    let mut said = Vec::new();
    // It ends when the caller goes, which Windows tells as an error.
    let _ = caller.take(LONGEST as u64 + 1).read_to_end(&mut said).await;
    (said.len() <= LONGEST)
        .then(|| String::from_utf8(said).ok())
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    fn given(words: &[&str]) -> Option<(String, String)> {
        read(words.iter().map(|word| (*word).to_owned())).map(|opened| (opened.api, opened.link))
    }

    #[test]
    fn only_one_link_is_a_link() {
        let api = "http://localhost:8080/";
        let link = "xove-dev://signed-in?code=a";
        assert_eq!(given(&[LINK, api, link]), Some((api.into(), link.into())));
        assert_eq!(
            given(&[LINK, api, link, "--more"]),
            Some((api.into(), String::new()))
        );
        assert_eq!(given(&[LINK, api]), Some((api.into(), String::new())));
        assert_eq!(given(&[LINK]), None);
        assert_eq!(given(&[]), None);
        assert_eq!(given(&[link]), None);
    }

    #[test]
    fn a_new_one_reads_the_link_it_is_given() {
        let (api, link) = ("http://localhost:8080/", "xove-dev://a?b=c d");
        let given = read(handed(api, link).into_iter()).unwrap();
        assert_eq!((given.api.as_str(), given.link.as_str()), (api, link));
    }

    #[tokio::test]
    async fn links_are_handed_to_the_open_one() {
        let name = format!("test link {}", std::process::id());
        let (tell, told) = mpsc::channel();
        let listening = tokio::spawn(listen(name.clone(), move |link| tell.send(link).unwrap()));
        let handed = tokio::task::spawn_blocking(move || {
            for link in ["xove-dev://a", "", "xove-dev://é"] {
                hand_over(&name, link).unwrap();
                assert_eq!(told.recv_timeout(Duration::from_secs(5)).as_deref(), Ok(link));
            }
            // Too long is no link, and the next one still gets there.
            hand_over(&name, &"a".repeat(LONGEST + 1)).unwrap();
            hand_over(&name, "last").unwrap();
            assert_eq!(told.recv_timeout(Duration::from_secs(5)).as_deref(), Ok("last"));
        });
        handed.await.unwrap();
        listening.abort();
    }

    #[tokio::test]
    async fn it_waits_for_the_one_before_it_to_be_gone() {
        let name = format!("test link after {}", std::process::id());
        let before = tokio::spawn(listen(name.clone(), |_| ()));
        tokio::time::sleep(Duration::from_millis(100)).await;
        let (tell, told) = mpsc::channel();
        let after = tokio::spawn(listen(name.clone(), move |link| tell.send(link).unwrap()));
        tokio::time::sleep(Duration::from_millis(100)).await;
        before.abort();
        let _ = before.await;
        tokio::task::spawn_blocking(move || {
            hand_over(&name, "xove-dev://a").unwrap();
            assert_eq!(
                told.recv_timeout(Duration::from_secs(5)).as_deref(),
                Ok("xove-dev://a")
            );
        })
        .await
        .unwrap();
        after.abort();
    }
}
