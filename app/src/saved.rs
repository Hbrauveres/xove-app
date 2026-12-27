//! The session, kept from one time to the next in a small file. Windows encrypts it for this person's account: on
//! another PC, or for another person, it can't be read.
use std::{
    fs, io,
    path::{Path, PathBuf},
    ptr::{null, null_mut},
    slice,
};
use tokio::sync::watch;
use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    },
};
use xove_core::{api::Api, live::Server, now::Now};

/// Whether to encrypt or to read.
#[derive(Clone, Copy)]
enum Way {
    In,
    Out,
}

fn through_windows(bytes: &[u8], way: Way) -> io::Result<Vec<u8>> {
    let given = CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(bytes.len()).map_err(io::Error::other)?,
        pbData: bytes.as_ptr().cast_mut(),
    };
    let mut made = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: null_mut(),
    };
    let (quiet, none) = (CRYPTPROTECT_UI_FORBIDDEN, null());
    // SAFETY: Windows only reads `given`, which is alive during the call, and fills `made`.
    let done = unsafe {
        match way {
            Way::In => CryptProtectData(&given, null(), none, null(), null(), quiet, &mut made),
            Way::Out => CryptUnprotectData(&given, null_mut(), none, null(), null(), quiet, &mut made),
        }
    };
    if done == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: Windows gave this many bytes there, for us to free.
    unsafe {
        let copy = slice::from_raw_parts(made.pbData, made.cbData as usize).to_vec();
        LocalFree(made.pbData.cast());
        Ok(copy)
    }
}

/// None when there's none, or when it isn't this person's.
pub fn read(file: &Path) -> Option<String> {
    let bytes = through_windows(&fs::read(file).ok()?, Way::Out).ok()?;
    String::from_utf8(bytes).ok()
}

fn write(file: &Path, session: Option<&str>) -> io::Result<()> {
    let Some(session) = session else {
        return match fs::remove_file(file) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        };
    };
    let bytes = through_windows(session.as_bytes(), Way::In)?;
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    let new = file.with_extension("new");
    fs::write(&new, bytes)?;
    fs::rename(new, file)
}

/// Stays after signing out: only that someone was here, and nothing about who.
fn mark(file: &Path) -> PathBuf {
    file.with_file_name("been-here")
}

/// Whether someone has signed in on this PC before.
pub fn been_here(file: &Path) -> bool {
    mark(file).exists()
}

/// Keeps the file as the session is, each time something changes. `kept` is called when there's one.
pub async fn follow(mut news: watch::Receiver<Now>, api: Api, file: PathBuf, kept: impl Fn()) {
    let mut last = read(&file);
    loop {
        let known = news.borrow_and_update().me.is_some();
        let session = api.session();
        // Only one that's someone's: the API said whose.
        if session != last && (known || session.is_none()) {
            if let Err(error) = write(&file, session.as_deref()) {
                eprintln!("The session wasn't saved: {error}");
            }
            if session.is_some() {
                let _ = fs::write(mark(&file), "");
                kept();
            }
            last = session;
        }
        if news.changed().await.is_err() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn it_is_kept_as_it_changes_and_who_was_here_is_only_a_mark() {
        let folder = std::env::temp_dir().join(format!("xove been here {}", std::process::id()));
        let file = folder.join("session");
        let addresses = xove_core::addresses::Addresses::from_settings(|_| None).unwrap();
        let api = Api::new(&addresses).unwrap();
        let (tell, news) = watch::channel(Now::default());
        let (note, mut noted) = tokio::sync::mpsc::unbounded_channel();
        let following = tokio::spawn(follow(news, api.clone(), file.clone(), move || {
            let _ = note.send(());
        }));
        assert!(!been_here(&file));
        assert!(api.use_session("my-session"));
        tell.send_replace(Now::default());
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        assert!(!file.exists() && !been_here(&file), "nobody's yet");
        let me = r#"{"code":"A","name":"Ana","picture":null,"status":"MEMBER"}"#;
        tell.send_replace(Now {
            me: serde_json::from_str(me).ok(),
            ..Now::default()
        });
        noted.recv().await.unwrap();
        assert_eq!(read(&file).as_deref(), Some("my-session"));
        assert!(been_here(&file));
        api.forget();
        tell.send_replace(Now::signed_out(false));
        drop(tell);
        following.await.unwrap();
        assert!(!file.exists() && been_here(&file));
        assert_eq!(fs::read(mark(&file)).unwrap(), b"");
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn it_comes_back_only_as_it_was_and_is_never_written_plainly() {
        let folder = std::env::temp_dir().join(format!("xove saved {}", std::process::id()));
        let file = folder.join("session");
        assert_eq!(read(&file), None);
        write(&file, None).unwrap();
        write(&file, Some("my-session")).unwrap();
        assert_eq!(read(&file).as_deref(), Some("my-session"));
        let mut bytes = fs::read(&file).unwrap();
        assert!(!bytes.windows(10).any(|part| part == b"my-session"));
        // Changed, or made by anyone else.
        *bytes.last_mut().unwrap() ^= 1;
        fs::write(&file, bytes).unwrap();
        assert_eq!(read(&file), None);
        fs::write(&file, "my-session").unwrap();
        assert_eq!(read(&file), None);
        write(&file, None).unwrap();
        assert!(!file.exists());
        fs::remove_dir_all(folder).unwrap();
    }
}
