//! The log on this PC: what Xovê did, for whoever helps with a problem. It's never sent anywhere. What it can say is
//! `xove_core::log`'s, which has no way in for a name, a title or a token.
//!
//! Only one thread writes, so nobody who says something waits for the disk. Each part is two files that take turns: when
//! one is full it takes the place of the older one, which goes. So it never grows, and nothing that was written is written
//! again: a crash or a power cut can only leave its last line in half.
use crate::crash;
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, OnceLock,
        atomic::{AtomicU32, Ordering::Relaxed},
        mpsc::{self, Receiver, SyncSender},
    },
    thread,
    time::Duration,
};
use windows::{
    Win32::Graphics::Dxgi::{CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, IDXGIDevice, IDXGIFactory1},
    core::Interface,
};
use windows_sys::{
    Wdk::System::SystemServices::RtlGetVersion, Win32::System::SystemInformation::OSVERSIONINFOW,
};
use xove_core::log::{Card, CardName, Entry};

/// Of each file. The sharing of some hours that don't go well, or of days that do.
const MOST: u64 = 64 * 1024;
/// How each file begins. One that begins otherwise is another version's, or was broken, and is begun again.
const FIRST: &str = "Xovê's log, 1\r\n";
/// Xovê itself, and then what each share says.
pub const XOVE: &str = "xove.txt";
pub const SHARING: &str = "sharing.txt";
pub const CAMERA: &str = "camera.txt";
/// Entries on their way to the disk. More than these at once are only counted.
const WAITING: usize = 256;
/// How long the end of Xovê may wait for the last ones.
const LAST: Duration = Duration::from_secs(if cfg!(test) { 10 } else { 1 });

/// One part of the log, for whoever says something in it. It can be said from any thread, and never waits.
#[derive(Clone)]
pub struct Log(Option<Arc<Part>>);

struct Part {
    file: PathBuf,
    missed: AtomicU32,
}

enum Do {
    Write(Arc<Part>, String, Box<Entry>),
    /// Asks Windows about this PC, which can take a moment.
    Describe(Arc<Part>),
    Say(mpsc::Sender<()>),
}

/// Where this Xovê says what isn't about a share. Nowhere in the tests.
static XOVES: OnceLock<Log> = OnceLock::new();

/// The thread that writes, which begins with the first entry. None when Windows gives no thread.
fn writer() -> Option<&'static SyncSender<Do>> {
    static WRITER: OnceLock<Option<SyncSender<Do>>> = OnceLock::new();
    let made = WRITER.get_or_init(|| {
        let (to, asked) = mpsc::sync_channel(WAITING);
        let begun = thread::Builder::new()
            .name("log".into())
            .spawn(move || write_all(&asked));
        begun.ok().map(|_| to)
    });
    made.as_ref()
}

fn write_all(asked: &Receiver<Do>) {
    for one in asked {
        match one {
            Do::Write(part, when, entry) => {
                let missed = part.missed.swap(0, Relaxed);
                if missed > 0 {
                    write(&part.file, &when, &Entry::Missed(missed));
                }
                write(&part.file, &when, &entry);
            }
            Do::Describe(part) => {
                for entry in this_pc() {
                    write(&part.file, &crash::now(), &entry);
                }
            }
            Do::Say(done) => _ = done.send(()),
        }
    }
}

/// Also in the terminal that opened it.
fn write(file: &Path, when: &str, entry: &Entry) {
    println!("Log: {entry}");
    // A full disk is no reason to stop anything.
    let _ = add(file, &format!("{when} {entry}\r\n"), MOST);
}

impl Log {
    /// None: it's said nowhere.
    pub fn new(file: Option<PathBuf>) -> Self {
        let missed = AtomicU32::new(0);
        Self(file.map(|file| Arc::new(Part { file, missed })))
    }

    pub fn add(&self, entry: Entry) {
        if let Some(part) = &self.0
            && let Some(writer) = writer()
            && writer
                .try_send(Do::Write(part.clone(), crash::now(), Box::new(entry)))
                .is_err()
        {
            part.missed.fetch_add(1, Relaxed);
        }
    }
}

/// From now on this Xovê's own part is in this folder.
pub fn keep_in(folder: &Path) {
    let _ = XOVES.set(Log::new(Some(folder.join(XOVE))));
}

/// Said by this Xovê, from anywhere in it.
pub fn note(entry: Entry) {
    if let Some(log) = XOVES.get() {
        log.add(entry);
    }
}

/// Which Windows this is, and its graphics cards.
pub fn describe_this_pc() {
    if let Some(Log(Some(part))) = XOVES.get()
        && let Some(writer) = writer()
    {
        let _ = writer.try_send(Do::Describe(part.clone()));
    }
}

/// Waits for what was said so far to be written, if that doesn't take long.
pub fn written() {
    let (done, is_done) = mpsc::channel();
    if let Some(writer) = writer()
        && writer.try_send(Do::Say(done)).is_ok()
    {
        let _ = is_done.recv_timeout(LAST);
    }
}

/// All of the log in this folder, the oldest first, for the person to hand over. It reads files: not for the window's thread.
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "the button that copies it isn't drawn yet")
)]
pub fn text(folder: &Path) -> String {
    written();
    let mut lines = Vec::new();
    for part in [XOVE, SHARING, CAMERA] {
        let file = folder.join(part);
        for file in [older(&file), file] {
            lines.extend(read(&file));
        }
    }
    // By its time, which each line begins with. Those of the same second stay as they were.
    lines.sort_by(|one, other| one[..TIME.len()].cmp(&other[..TIME.len()]));
    lines.iter().map(|line| format!("{line}\r\n")).collect()
}

const TIME: &str = "0000-00-00 00:00:00";

/// The whole lines of one file, without what a power cut left in it.
fn read(file: &Path) -> Vec<String> {
    let all = fs::read(file).unwrap_or_default();
    let all = String::from_utf8_lossy(&all);
    let lines = all.strip_prefix(FIRST).unwrap_or_default().split("\r\n");
    let is_whole = |line: &&str| {
        let time = line.as_bytes().iter().zip(TIME.bytes());
        line.len() > TIME.len()
            && time.clone().all(|(is, as_in)| match as_in {
                b'0' => is.is_ascii_digit(),
                _ => *is == as_in,
            })
            && !line.contains(|letter: char| letter.is_control() || letter == char::REPLACEMENT_CHARACTER)
    };
    lines.filter(is_whole).map(str::to_owned).collect()
}

/// `xove.old.txt`
fn older(file: &Path) -> PathBuf {
    file.with_extension("old.txt")
}

fn add(file: &Path, line: &str, most: u64) -> io::Result<()> {
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    let open = || OpenOptions::new().read(true).append(true).create(true).open(file);
    let mut log = open()?;
    let long = log.metadata()?.len();
    let mut start = if long == 0 { FIRST } else { "" };
    let is_ours = long == 0 || begins_well(&mut log)?;
    if !is_ours || long + line.len() as u64 > most {
        drop(log);
        // When someone keeps the older one open it can't take its place, and this one is begun again: it never grows.
        if !is_ours || fs::rename(file, older(file)).is_err() {
            File::create(file)?;
        }
        log = open()?;
        start = FIRST;
    } else if long > 0 && !ends_well(&mut log)? {
        start = "\r\n";
    }
    log.write_all(format!("{start}{line}").as_bytes())
}

fn begins_well(log: &mut File) -> io::Result<bool> {
    let mut first = Vec::new();
    Read::take(&mut *log, FIRST.len() as u64).read_to_end(&mut first)?;
    Ok(first == FIRST.as_bytes())
}

fn ends_well(log: &mut File) -> io::Result<bool> {
    let mut last = [0];
    log.seek(SeekFrom::End(-1))?;
    log.read_exact(&mut last)?;
    Ok(last == *b"\n")
}

fn this_pc() -> Vec<Entry> {
    let mut all = vec![Entry::Windows {
        version: windows_version(),
    }];
    all.extend(cards().unwrap_or_default().into_iter().map(Entry::Card));
    all
}

/// The real one: others answer as an older Windows would.
fn windows_version() -> [u32; 3] {
    // SAFETY: plain numbers, all of which can be 0, that Windows fills in once it knows how big it is.
    let about = unsafe {
        let mut about: OSVERSIONINFOW = std::mem::zeroed();
        about.dwOSVersionInfoSize = size_of::<OSVERSIONINFOW>() as u32;
        RtlGetVersion(&mut about);
        about
    };
    [about.dwMajorVersion, about.dwMinorVersion, about.dwBuildNumber]
}

/// Those of this PC, as Windows lists them. Nothing is opened on them.
fn cards() -> windows::core::Result<Vec<Card>> {
    let mut all = Vec::new();
    // SAFETY: plain questions, whose answers are checked.
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1()?;
        // The list ends with an error.
        while let Ok(adapter) = factory.EnumAdapters1(all.len() as u32) {
            let about = adapter.GetDesc1()?;
            let driver = adapter.CheckInterfaceSupport(&IDXGIDevice::IID).ok();
            all.push((
                about.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 == 0,
                Card {
                    name: CardName::of(String::from_utf16_lossy(&about.Description).trim_end_matches('\0')),
                    maker: about.VendorId,
                    model: about.DeviceId,
                    driver: driver.map(in_parts),
                },
            ));
        }
    }
    Ok(all
        .into_iter()
        .filter_map(|(is_real, card)| is_real.then_some(card))
        .collect())
}

fn in_parts(driver: i64) -> [u16; 4] {
    [48, 32, 16, 0].map(|at| (driver >> at) as u16)
}

#[cfg(test)]
mod tests {
    use super::*;
    use xove_core::{
        log::{Call, Share, Why},
        now::Link,
        room::Kind,
    };

    fn in_a_folder() -> (tempfile::TempDir, PathBuf) {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("made").join(XOVE);
        (folder, file)
    }

    fn line(number: u32) -> String {
        format!("2027-01-01 10:00:00 line {number}\r\n")
    }

    #[test]
    fn it_never_grows_and_the_oldest_go_first() {
        let (_folder, file) = in_a_folder();
        for number in 0..200 {
            add(&file, &line(number), 500).unwrap();
            for one in [&file, &older(&file)] {
                assert!(fs::metadata(one).map_or(0, |about| about.len()) <= 500);
            }
        }
        assert_eq!(fs::read_dir(file.parent().unwrap()).unwrap().count(), 2);
        let mut all = read(&older(&file));
        all.extend(read(&file));
        let last: Vec<_> = (200 - all.len() as u32..200)
            .map(|n| line(n).trim_end().to_owned())
            .collect();
        assert!(all.len() > 12, "more than one file of them: {}", all.len());
        assert_eq!(all, last);
    }

    #[test]
    fn it_doesnt_grow_when_the_older_one_cant_go() {
        let (_folder, file) = in_a_folder();
        // A folder in its place, as one that someone keeps open.
        fs::create_dir_all(older(&file)).unwrap();
        for number in 0..100 {
            add(&file, &line(number), 500).unwrap();
            assert!(fs::metadata(&file).unwrap().len() <= 500);
        }
        assert_eq!(read(&file).last().unwrap(), line(99).trim_end());
    }

    #[test]
    fn a_power_cut_loses_no_more_than_its_last_line() {
        // What Windows may leave: half a line, half a letter, or room that was never written.
        let broken: [&[u8]; 4] = [
            b"2027-01-01 10:0",
            b"2027-01-01 10:00:00 Xov\xC3",
            &[0; 300],
            b"\r",
        ];
        for left in broken {
            let (_folder, file) = in_a_folder();
            add(&file, &line(1), 5000).unwrap();
            let mut log = OpenOptions::new().append(true).open(&file).unwrap();
            log.write_all(left).unwrap();
            drop(log);
            assert_eq!(read(&file).first().unwrap(), line(1).trim_end(), "{left:?}");
            add(&file, &line(2), 5000).unwrap();
            let all = read(&file);
            assert_eq!(all.first().unwrap(), line(1).trim_end());
            assert_eq!(all.last().unwrap(), line(2).trim_end(), "{left:?}");
            assert!(all.iter().all(|line| !line.contains('\0')));
        }
    }

    #[test]
    fn what_another_version_wrote_there_isnt_kept_or_read() {
        for before in ["2026-12-31 10:00:00 chat.exe: it broke\r\n", "Xov", "\0\0\0\0"] {
            let (_folder, file) = in_a_folder();
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(&file, before).unwrap();
            assert!(read(&file).is_empty());
            add(&file, &line(1), 5000).unwrap();
            assert_eq!(fs::read_to_string(&file).unwrap(), format!("{FIRST}{}", line(1)));
        }
    }

    #[test]
    fn its_text_is_all_of_it_in_order() {
        let folder = tempfile::tempdir().unwrap();
        let at = |part: &str, time: &str, what: &str| {
            let line = format!("2027-01-01 {time} {what}\r\n");
            add(&folder.path().join(part), &line, MOST).unwrap();
        };
        at(SHARING, "10:00:02", "second");
        at(XOVE, "10:00:01", "first");
        at(XOVE, "10:00:03", "third");
        at(XOVE, "10:00:03", "and its next");
        at(CAMERA, "10:00:04", "fourth");
        fs::rename(folder.path().join(CAMERA), older(&folder.path().join(CAMERA))).unwrap();
        // Others' files are none of it.
        fs::write(folder.path().join("session"), "secret").unwrap();
        let text = text(folder.path());
        let said: Vec<_> = text.lines().map(|line| &line[TIME.len() + 1..]).collect();
        assert_eq!(said, ["first", "second", "third", "and its next", "fourth"]);
    }

    #[test]
    fn whats_said_gets_there_in_order_from_any_thread() {
        let (_folder, file) = in_a_folder();
        let log = Log::new(Some(file.clone()));
        let other = log.clone();
        log.add(Entry::Api(Link::Live));
        let does = thread::spawn(move || other.add(Entry::Share(Kind::Screen, Share::SentAgain)));
        does.join().unwrap();
        log.add(Entry::Video(Call::NotReached(Some(Why::of("os error 10061")))));
        written();
        let all = read(&file);
        let said: Vec<_> = all.iter().map(|line| &line[TIME.len() + 1..]).collect();
        assert_eq!(
            said,
            [
                "API: connected",
                "screen: sent again, after a cut",
                "video: not reached, trying again: os error 10061"
            ]
        );
        Log::new(None).add(Entry::Closed);
    }

    #[test]
    fn what_was_missed_is_counted() {
        let (_folder, file) = in_a_folder();
        let log = Log::new(Some(file.clone()));
        log.0.as_ref().unwrap().missed.store(7, Relaxed);
        log.add(Entry::Closed);
        log.add(Entry::Closed);
        written();
        let all = read(&file);
        assert!(all[0].ends_with(" 7 lines weren't written"), "{all:?}");
        assert_eq!(all.len(), 3);
    }

    #[test]
    fn this_pc_is_known_by_its_windows_and_its_cards() {
        let all = this_pc();
        let Entry::Windows { version } = all[0] else {
            panic!("{all:?}")
        };
        assert!(version[0] >= 10 && version[2] >= 10_000, "{version:?}");
        assert!(all[1..].iter().all(|one| matches!(one, Entry::Card(_))));
        assert_eq!(in_parts(0x0020_0000_5622_0BD1), [32, 0, 0x5622, 0x0BD1]);
    }
}
