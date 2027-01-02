//! Start with Windows. It's off until the person turns it on, and Windows' own settings can turn it off again, so what's
//! shown is always read from there.
use std::{env, io, path::Path, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::{ERROR_FILE_NOT_FOUND, WIN32_ERROR},
    System::Registry::{
        HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_BINARY, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW,
        RegSetKeyValueW,
    },
};

/// Says that what follows is the API's address, and that Xovê opens in the tray. It says nothing else.
const TRAY: &str = "--tray";
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// Where Windows' settings keep what was turned off there.
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";

/// The API of the Xovê that Windows started, if it did.
pub fn given() -> Option<String> {
    // Only the API's address, as in `XOVE_API_URL`, and it's checked in the same way.
    // nosemgrep: rust.lang.security.args.args
    read(env::args().skip(1))
}

fn read(mut given: impl Iterator<Item = String>) -> Option<String> {
    (given.next()? == TRAY).then(|| given.next()).flatten()
}

/// What Windows starts when someone signs in to it. The tests have a made-up one.
pub trait Store {
    fn command(&self, name: &str) -> Option<String>;
    /// It wasn't turned off in Windows' settings.
    fn is_let(&self, name: &str) -> bool;
    fn starts(&self, name: &str, command: &str) -> io::Result<()>;
    fn forgets(&self, name: &str) -> io::Result<()>;
}

pub struct Starts {
    store: Box<dyn Store>,
    /// Each server's Xovê has its own.
    name: String,
    command: String,
}

impl Starts {
    pub fn new(store: impl Store + 'static, program: &Path, name: &str, api: &str) -> Self {
        Self {
            store: Box::new(store),
            name: format!("Xove {name}"),
            command: format!(r#""{}" {TRAY} "{api}""#, program.display()),
        }
    }

    /// Windows starts this very program.
    pub fn is_on(&self) -> bool {
        self.store.command(&self.name).as_ref() == Some(&self.command) && self.store.is_let(&self.name)
    }

    /// The person turned it on or off in Xovê.
    pub fn turn(&self, on: bool) -> io::Result<()> {
        // Forgotten first: what Windows' settings said about the last one goes with it.
        self.store.forgets(&self.name)?;
        if on {
            self.store.starts(&self.name, &self.command)?;
        }
        Ok(())
    }
}

/// Windows' own, for this person only.
pub struct Registry;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn done(error: WIN32_ERROR) -> io::Result<()> {
    if error == 0 || error == ERROR_FILE_NOT_FOUND {
        return Ok(());
    }
    Err(io::Error::from_raw_os_error(error as i32))
}

/// The value's bytes, when it's there and of this kind.
fn value(key: &str, name: &str, kind: u32) -> Option<Vec<u8>> {
    let (key, name) = (wide(key), wide(name));
    let mut bytes = vec![0u8; 4096];
    let mut size = bytes.len() as u32;
    // SAFETY: texts that end in 0, and room for as many bytes as `size` says, all alive during the call.
    let error = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            kind,
            null_mut(),
            bytes.as_mut_ptr().cast(),
            &mut size,
        )
    };
    bytes.truncate(size as usize);
    (error == 0).then_some(bytes)
}

fn forget(key: &str, name: &str) -> io::Result<()> {
    let (key, name) = (wide(key), wide(name));
    // SAFETY: texts that end in 0, alive during the call.
    done(unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr()) })
}

/// What Windows' settings write for one of these: an even number lets it start.
fn lets(written: Option<&[u8]>) -> bool {
    written
        .and_then(|bytes| bytes.first())
        .is_none_or(|first| first % 2 == 0)
}

impl Store for Registry {
    fn command(&self, name: &str) -> Option<String> {
        let bytes = value(RUN, name, RRF_RT_REG_SZ)?;
        let letters: Vec<u16> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| u16::from_le_bytes(*pair))
            .collect();
        Some(
            String::from_utf16_lossy(&letters)
                .trim_end_matches('\0')
                .to_owned(),
        )
    }

    fn is_let(&self, name: &str) -> bool {
        lets(value(APPROVED, name, RRF_RT_REG_BINARY).as_deref())
    }

    fn starts(&self, name: &str, command: &str) -> io::Result<()> {
        let (key, name, value) = (wide(RUN), wide(name), wide(command));
        // SAFETY: texts that end in 0, alive during the call, and the value's own size in bytes.
        done(unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                name.as_ptr(),
                REG_SZ,
                value.as_ptr().cast(),
                size_of_val(value.as_slice()) as u32,
            )
        })
    }

    fn forgets(&self, name: &str) -> io::Result<()> {
        forget(RUN, name)?;
        forget(APPROVED, name)
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::{cell::RefCell, collections::HashMap, rc::Rc};

    /// What it starts, and what was turned off in Windows' settings. Nothing of it is this PC's.
    #[derive(Clone, Default)]
    pub struct MadeUp {
        pub runs: Rc<RefCell<HashMap<String, String>>>,
        pub off: Rc<RefCell<Vec<String>>>,
        pub fails: bool,
    }

    impl Store for MadeUp {
        fn command(&self, name: &str) -> Option<String> {
            self.runs.borrow().get(name).cloned()
        }

        fn is_let(&self, name: &str) -> bool {
            !self.off.borrow().iter().any(|off| off == name)
        }

        fn starts(&self, name: &str, command: &str) -> io::Result<()> {
            if self.fails {
                return Err(io::Error::other("no"));
            }
            self.runs.borrow_mut().insert(name.into(), command.into());
            Ok(())
        }

        fn forgets(&self, name: &str) -> io::Result<()> {
            self.runs.borrow_mut().remove(name);
            self.off.borrow_mut().retain(|off| off != name);
            Ok(())
        }
    }

    pub fn of(store: &MadeUp) -> Starts {
        let program = Path::new(r"C:\Programs\Xovê\xove.exe");
        Starts::new(store.clone(), program, "xove.app", "https://xove.app/")
    }

    #[test]
    fn its_off_until_its_turned_on_and_then_windows_opens_it_in_the_tray() {
        let store = MadeUp::default();
        let starts = of(&store);
        assert!(!starts.is_on());
        starts.turn(true).unwrap();
        assert!(starts.is_on());
        let command = store.runs.borrow()["Xove xove.app"].clone();
        let program = r#""C:\Programs\Xovê\xove.exe""#;
        assert_eq!(command, format!(r#"{program} --tray "https://xove.app/""#));
        starts.turn(false).unwrap();
        assert!(!starts.is_on() && store.runs.borrow().is_empty());
    }

    #[test]
    fn turned_off_in_windows_settings_its_off_here_and_can_be_turned_on_again() {
        let store = MadeUp::default();
        let starts = of(&store);
        starts.turn(true).unwrap();
        store.off.borrow_mut().push("Xove xove.app".into());
        assert!(!starts.is_on());
        starts.turn(true).unwrap();
        assert!(starts.is_on());
    }

    #[test]
    fn another_xove_isnt_this_one() {
        let store = MadeUp::default();
        let starts = of(&store);
        let other = Path::new(r"D:\old\xove.exe");
        Starts::new(store.clone(), other, "xove.app", "https://xove.app/")
            .turn(true)
            .unwrap();
        assert!(!starts.is_on());
        Starts::new(store.clone(), other, "stage.xove.app", "https://stage.xove.app/")
            .turn(true)
            .unwrap();
        starts.turn(true).unwrap();
        assert!(starts.is_on());
        assert_eq!(store.runs.borrow().len(), 2);
    }

    #[test]
    fn windows_settings_say_off_with_an_odd_number() {
        assert!(lets(None) && lets(Some(&[2, 0, 0])) && lets(Some(&[6])) && lets(Some(&[])));
        assert!(!lets(Some(&[3, 0, 0])) && !lets(Some(&[7])));
    }

    #[test]
    fn only_its_own_word_opens_it_in_the_tray() {
        let given = |words: &[&str]| read(words.iter().map(|word| (*word).to_owned()));
        assert_eq!(given(&["--tray", "https://a/"]), Some("https://a/".into()));
        assert_eq!(given(&["--tray"]), None);
        assert_eq!(given(&["--link", "--tray", "https://a/"]), None);
        assert_eq!(given(&[]), None);
    }
}
