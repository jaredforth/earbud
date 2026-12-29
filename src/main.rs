use rustyline::{
    error::ReadlineError, Cmd as Key, ConditionalEventHandler, DefaultEditor, Event, EventContext, EventHandler, KeyCode,
    KeyEvent, Modifiers, RepeatCount,
};
use std::io::IsTerminal;
use std::process::Command;
use std::sync::{atomic::{AtomicBool, Ordering}, Arc};

#[derive(Clone, Debug, PartialEq)]
struct Video {
    id: String,
    title: String,
    duration: String,
    channel: String,
    channel_id: String,
    url: String,
}

#[derive(Debug, PartialEq)]
enum Cmd {
    Empty,
    Quit,
    Help,
    List,
    Play(usize),
    Channel(usize),
    Open(String),
    Music,
    All,
    Back,
    Save(usize),
    Unsave(usize),
    Saved,
    Search(String),
}

const HELP: &str = "<text>  search YouTube\n<number>  play that result (audio only)\nlist     show last results\nchannel <number>  list that result's channel uploads\nopen <url>  list a channel or playlist URL\nmusic    toggle YouTube Music mode (songs, albums)\nall      play every result in order (e.g. a whole album)\nsave <number>  save that result (song, video or album) to your list
unsave <number>  remove that result from your list
saved    show your saved list (pick a track to queue the rest)
back     return to the previous list (or backspace on an empty prompt)\nhelp     this help\nquit     exit (or ctrl-d)\nWhile playing: space pauses, left/right arrows go to the previous/next track, q stops.\nPicking a track from an album, channel or playlist queues the rest of the list.";

fn parse_command(line: &str) -> Cmd {
    let line = line.trim();
    match line {
        "" => Cmd::Empty,
        "quit" | "exit" => Cmd::Quit,
        "help" | "?" => Cmd::Help,
        "list" => Cmd::List,
        "music" => Cmd::Music,
        "all" => Cmd::All,
        "back" => Cmd::Back,
        "saved" => Cmd::Saved,
        _ if line.starts_with("save ") || line.starts_with("unsave ") => {
            let (word, rest) = line.split_once(' ').unwrap();
            match rest.trim().parse() {
                Ok(n) if word == "save" => Cmd::Save(n),
                Ok(n) => Cmd::Unsave(n),
                Err(_) => Cmd::Search(line.to_string()),
            }
        }
        _ if line.starts_with("channel ") => match line[8..].trim().parse() {
            Ok(n) => Cmd::Channel(n),
            Err(_) => Cmd::Search(line.to_string()),
        },
        _ if line.starts_with("open ") => Cmd::Open(line[5..].trim().to_string()),
        _ => match line.parse::<usize>() {
            Ok(n) => Cmd::Play(n),
            Err(_) => Cmd::Search(line.to_string()),
        },
    }
}

/// yt-dlp prints the literal "NA" for missing fields.
fn na(s: &str) -> String {
    if s == "NA" { String::new() } else { s.into() }
}

fn parse_videos(out: &str) -> Vec<Video> {
    out.lines()
        .filter_map(|l| {
            let mut f = l.split('\t');
            Some(Video {
                id: f.next()?.into(),
                title: f.next()?.into(),
                duration: na(f.next()?),
                channel: na(f.next().unwrap_or("")),
                channel_id: f.next().filter(|s| *s != "NA").unwrap_or("").into(),
                url: f.next().unwrap_or("").into(),
            })
        })
        .collect()
}

/// Saved list: one tab-separated video per line (the format `parse_videos` reads).
/// $EARBUD_SAVED, else ~/.earbud/saved.tsv.
fn saved_path() -> std::path::PathBuf {
    std::env::var_os("EARBUD_SAVED").map(Into::into).unwrap_or_else(|| {
        std::path::Path::new(&std::env::var_os("HOME").unwrap_or_default()).join(".earbud/saved.tsv")
    })
}

fn load_saved() -> Vec<Video> {
    parse_videos(&std::fs::read_to_string(saved_path()).unwrap_or_default())
}

fn video_line(v: &Video) -> String {
    let clean = |s: &str| s.replace(['\t', '\n'], " ");
    [&v.id, &v.title, &v.duration, &v.channel, &v.channel_id, &v.url].map(|f| clean(f)).join("\t")
}

fn store_saved(vs: &[Video]) -> std::io::Result<()> {
    let p = saved_path();
    if let Some(dir) = p.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(p, vs.iter().map(|v| video_line(v) + "\n").collect::<String>())
}

/// Adds `v` unless already saved (by id); false if it was a duplicate.
fn add_saved(saved: &mut Vec<Video>, v: &Video) -> bool {
    let new = !saved.iter().any(|s| s.id == v.id);
    if new {
        saved.push(v.clone());
    }
    new
}

fn duration_suffix(v: &Video) -> String {
    if v.duration.is_empty() { String::new() } else { format!(" [{}]", v.duration) }
}

fn paint(text: &str, code: &str, color: bool) -> String {
    if color { format!("\x1b[{code}m{text}\x1b[0m") } else { text.into() }
}

/// Songs: plain title, dim artist. Albums: dim [album] tag, then plain name, dim artist.
fn format_video(i: usize, v: &Video, color: bool) -> String {
    let artist = if v.channel.is_empty() { String::new() } else { format!(" — {}", paint(&v.channel, "2", color)) };
    let (tag, name) = if is_browse(v) {
        (format!("{} ", paint("[album]", "2", color)), v.title.strip_prefix("Album - ").unwrap_or(&v.title))
    } else {
        (String::new(), v.title.as_str())
    };
    format!("{:>2}. {tag}{name}{}{artist}", i + 1, duration_suffix(v))
}

/// Colour only on a terminal, and not when NO_COLOR is set.
fn print_list(results: &[Video]) {
    let color = std::io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none();
    results.iter().enumerate().for_each(|(i, v)| println!("{}", format_video(i, v, color)));
}

/// 1-based pick from the last results.
fn select(results: &[Video], n: usize) -> Option<&Video> {
    results.get(n.wrapping_sub(1))
}

fn search_args(target: &str) -> Vec<String> {
    vec![
        "--flat-playlist".into(),
        "--print".into(),
        "%(id)s\t%(title)s\t%(duration_string)s\t%(channel)s\t%(channel_id)s\t%(url)s".into(),
        "--playlist-end=25".into(),
        target.into(),
    ]
}

// YouTube Music search filters (the `sp` param); the unfiltered page mixes in plain videos.
const SONGS: &str = "EgWKAQIIAWoMEA4QChADEAQQCRAF";
const ALBUMS: &str = "EgWKAQIYAWoMEA4QChADEAQQCRAF";

fn music_search_url(q: &str, filter: &str) -> String {
    let enc: String = q
        .bytes()
        .map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect();
    format!("https://music.youtube.com/search?q={enc}&sp={filter}")
}

fn is_browse(v: &Video) -> bool {
    v.url.contains("/browse/")
}

/// Tracks to play for pick `i`: just that one, or (queue) it and everything after it.
fn play_ids(results: &[Video], i: usize, queue: bool) -> Vec<&Video> {
    let end = if queue { results.len() } else { i + 1 };
    results[i..end].iter().filter(|v| !is_browse(v)).collect()
}

fn watch_url(id: &str) -> String {
    format!("https://www.youtube.com/watch?v={id}")
}

/// m3u playlist: each entry gets a title so mpv shows the song name, and a pre-resolved stream URL
/// (or, if resolving failed, the watch URL for mpv to resolve itself).
fn m3u(tracks: &[&Video], urls: &[Option<String>]) -> String {
    let entries = tracks.iter().zip(urls).map(|(v, u)| {
        let artist = if v.channel.is_empty() { String::new() } else { format!(" — {}", v.channel) };
        let label = format!("{}{artist}", v.title).replace('\n', " ");
        format!("#EXTINF:-1,{label}\n{}\n", u.clone().unwrap_or_else(|| watch_url(&v.id)))
    });
    format!("#EXTM3U\n{}", entries.collect::<String>())
}

fn mpv_args(playlist: &str, input_conf: &str) -> Vec<String> {
    vec![
        "--no-video".into(),
        "--ytdl-format=bestaudio".into(),
        "--msg-level=all=no,statusline=status".into(),
        "--term-playing-msg=".into(),
        "--term-status-msg=${playlist-pos-1}/${playlist-count}  ${media-title}  ${time-pos} / ${duration}".into(),
        format!("--input-conf={input_conf}"),
        format!("--playlist={playlist}"),
    ]
}

// Process glue below: thin wrappers, exercised by hand rather than unit tests.
fn fetch(target: &str, limit: usize) -> Result<Vec<Video>, String> {
    let out = Command::new("yt-dlp")
        .args(search_args(target))
        .output()
        .map_err(|e| format!("can't run yt-dlp (brew install yt-dlp): {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    let mut vs = parse_videos(&String::from_utf8_lossy(&out.stdout));
    vs.truncate(limit);
    resolve_meta(&mut vs);
    Ok(vs)
}

/// Songs then albums, searched in parallel.
/// ponytail: no artists (yt-dlp can't list artist pages); ytmusicapi would add them.
fn search_music(q: &str) -> Result<Vec<Video>, String> {
    let (songs, albums) = std::thread::scope(|s| {
        let songs = s.spawn(|| fetch(&music_search_url(q, SONGS), 15));
        let albums = fetch(&music_search_url(q, ALBUMS), 5);
        (songs.join().unwrap(), albums)
    });
    let mut all = songs?;
    all.extend(albums.unwrap_or_default()); // albums are a bonus; songs' errors are the ones that matter
    Ok(all)
}

/// Music search results come with no album title and no artist; look each up (in parallel).
/// ponytail: one yt-dlp process per result (~20 per search); a batched ytmusicapi call would be faster.
fn resolve_meta(vs: &mut [Video]) {
    let jobs: Vec<_> = vs
        .iter()
        .enumerate()
        .filter(|(_, v)| v.url.contains("music.youtube.com") && (v.title == "NA" || v.channel.is_empty()))
        .map(|(i, v)| {
            let u = v.url.clone();
            (i, std::thread::spawn(move || meta_of(&u)))
        })
        .collect();
    for (i, job) in jobs {
        let (title, artist) = job.join().unwrap_or_default();
        let v = &mut vs[i];
        if v.title == "NA" {
            v.title = if title.is_empty() { v.id.clone() } else { title };
        }
        v.channel = if v.channel.is_empty() { artist } else { std::mem::take(&mut v.channel) };
    }
}

/// (album title, artist) for a music URL. Songs have no album title; an album's artist is its first track's.
fn meta_of(url: &str) -> (String, String) {
    let args = ["--flat-playlist", "-I1", "--skip-download", "--print", "%(playlist_title)s\t%(artist,channel)s", url];
    let out = Command::new("yt-dlp").args(args).output();
    let text = out.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
    let mut f = text.split('\t');
    (na(f.next().unwrap_or("")), primary_artist(f.next().unwrap_or("")))
}

/// First credited artist; drops the "- Topic" suffix of auto-generated channels and yt-dlp's "NA".
/// ponytail: an artist whose name has ", " in it (e.g. "Tyler, the Creator") is cut at the comma.
fn primary_artist(s: &str) -> String {
    na(s.split(", ").next().unwrap_or("").trim_end_matches(" - Topic"))
}

fn channel_url(v: &Video) -> Option<String> {
    (!v.channel_id.is_empty()).then(|| format!("https://www.youtube.com/channel/{}/videos", v.channel_id))
}

fn play(v: &Video, tracks: &[&Video]) {
    println!("▶ {}{}", v.title, duration_suffix(v));
    run_mpv(tracks);
}

/// Downloads live next to the saved list, in <saved dir>/audio/, named `<title> [<id>].<ext>`;
/// an album's tracks sit in a folder named after the album. The id in the name is how we find them again.
fn audio_dir() -> std::path::PathBuf {
    saved_path().parent().unwrap_or(std::path::Path::new(".")).join("audio")
}

/// audio/<album>/ for a saved album. The title is remote text: no separators and no leading dots,
/// so it can't leave the audio directory.
fn album_dir(v: &Video) -> std::path::PathBuf {
    let name = v.title.strip_prefix("Album - ").unwrap_or(&v.title).replace(['/', '\\'], "_");
    let name = name.trim_start_matches('.');
    audio_dir().join(if name.is_empty() { &v.id } else { name })
}

/// A saved album's track list, kept beside its files so the album opens with no network.
fn saved_tracks(v: &Video) -> Option<Vec<Video>> {
    let t = parse_videos(&std::fs::read_to_string(album_dir(v).join("tracks.tsv")).ok()?);
    (!t.is_empty()).then_some(t)
}

fn local_file(id: &str) -> Option<String> {
    let (tag, old) = (format!(" [{id}]."), format!("{id}.")); // `old`: 0.2.0 named files <id>.<ext>
    let root = audio_dir();
    let subdirs = std::fs::read_dir(&root).ok()?.flatten().map(|e| e.path()).filter(|p| p.is_dir());
    std::iter::once(root.clone()).chain(subdirs).find_map(|d| {
        std::fs::read_dir(d).ok()?.flatten().map(|e| e.path()).find_map(|p| {
            let name = p.file_name()?.to_str()?;
            ((name.contains(&tag) || name.starts_with(&old)) && !name.ends_with(".part")).then(|| p.display().to_string())
        })
    })
}

fn download(v: &Video, dir: &std::path::Path) -> bool {
    let _ = std::fs::create_dir_all(dir);
    // yt-dlp makes the title safe for a file name
    let args = ["-f", "bestaudio", "--no-playlist", "-o", "%(title)s [%(id)s].%(ext)s", &watch_url(&v.id)];
    Command::new("yt-dlp").current_dir(dir).args(args).output().is_ok_and(|o| o.status.success())
}

fn stream_url(id: &str) -> Option<String> {
    if let Some(f) = local_file(id) {
        return Some(f);
    }
    let out = Command::new("yt-dlp").args(["-g", "-f", "bestaudio", &watch_url(id)]).output().ok()?;
    String::from_utf8_lossy(&out.stdout).lines().next().filter(|u| !u.is_empty()).map(str::to_string)
}

/// mpv's own yt-dlp hook costs ~8s per track (yt-dlp tells it to wait ~6s for the stream), which
/// shows up as a gap between tracks. So resolve every track's stream URL up front, in parallel,
/// wait that delay once, and hand mpv a playlist of ready-to-play URLs.
/// ponytail: start-up is ~9s however long the queue; resolving lazily ahead of the player would start sooner.
fn run_mpv(tracks: &[&Video]) {
    println!("loading {} track(s)…", tracks.len());
    let urls: Vec<Option<String>> = std::thread::scope(|s| {
        let jobs: Vec<_> = tracks.iter().map(|v| s.spawn(|| stream_url(&v.id))).collect();
        jobs.into_iter().map(|j| j.join().unwrap()).collect()
    });
    let wait = std::env::var("EARBUD_STREAM_WAIT").ok().and_then(|w| w.parse().ok()).unwrap_or(6);
    if tracks.iter().any(|v| local_file(&v.id).is_none()) {
        std::thread::sleep(std::time::Duration::from_secs(wait));
    }
    let tmp = std::env::temp_dir();
    let (queue, conf) = (tmp.join(format!("earbud-queue-{}.m3u", std::process::id())), tmp.join("earbud-input.conf"));
    let _ = std::fs::write(&queue, m3u(tracks, &urls));
    // arrows skip tracks instead of seeking
    let _ = std::fs::write(&conf, "LEFT playlist-prev\nRIGHT playlist-next\n");
    let args = mpv_args(&queue.display().to_string(), &conf.display().to_string());
    if let Err(e) = Command::new("mpv").args(args).status() {
        eprintln!("can't run mpv (brew install mpv): {e}");
    }
    let _ = std::fs::remove_file(&queue);
}

/// Replaces `results` and prints them; false if nothing was found.
fn show(results: &mut Vec<Video>, found: Result<Vec<Video>, String>) -> bool {
    match found {
        Ok(r) if r.is_empty() => println!("no results"),
        Ok(r) => {
            *results = r;
            print_list(results);
            return true;
        }
        Err(e) => eprintln!("{e}"),
    }
    false
}

/// Backspace on an empty prompt means "back": flag it and interrupt the read.
struct BackKey(Arc<AtomicBool>);

impl ConditionalEventHandler for BackKey {
    fn handle(&self, _: &Event, _: RepeatCount, _: bool, ctx: &EventContext) -> Option<Key> {
        ctx.line().is_empty().then(|| {
            self.0.store(true, Ordering::SeqCst);
            Key::Interrupt
        })
    }
}

/// First-run check: names the missing tools so a new user knows what to install.
fn missing_tools() -> Vec<&'static str> {
    ["yt-dlp", "mpv"]
        .into_iter()
        .filter(|t| Command::new(t).arg("--version").output().is_err())
        .collect()
}

fn main() {
    let missing = missing_tools();
    if !missing.is_empty() {
        eprintln!("missing: {0}\ninstall with: brew install {0}   (or your package manager)\n", missing.join(" "));
    }
    let mut rl = DefaultEditor::new().expect("terminal");
    let mut results: Vec<Video> = vec![];
    let mut music = false;
    let mut stack: Vec<(Vec<Video>, bool)> = vec![]; // earlier lists, for `back`
    let hotkey = Arc::new(AtomicBool::new(false));
    rl.bind_sequence(KeyEvent(KeyCode::Backspace, Modifiers::NONE), EventHandler::Conditional(Box::new(BackKey(hotkey.clone()))));
    let mut queue = false; // true when results are an album/channel/playlist, not a search
    println!("\x1b[31m(▶)\x1b[0m earbud — type to search, number to play, help for more");
    loop {
        let line = match rl.readline(if music { "music> " } else { "earbud> " }) {
            Ok(l) => l,
            Err(ReadlineError::Interrupted) if hotkey.swap(false, Ordering::SeqCst) => "back".into(),
            Err(ReadlineError::Interrupted) => continue,
            Err(_) => break,
        };
        let _ = rl.add_history_entry(line.trim());
        let prev = (results.clone(), queue);
        let mut shown = false; // set when a command replaced the list
        match parse_command(&line) {
            Cmd::Empty => {}
            Cmd::Quit => break,
            Cmd::Help => println!("{HELP}"),
            Cmd::List => print_list(&results),
            Cmd::Play(n) => match select(&results, n) {
                Some(v) if is_browse(v) => {
                    let found = saved_tracks(v).map(Ok).unwrap_or_else(|| fetch(&v.url, 25));
                    shown = show(&mut results, found);
                    if shown {
                        queue = true;
                    }
                }
                Some(v) => play(v, &play_ids(&results, n - 1, queue)),
                None => println!("no result {n}; search first"),
            },
            Cmd::Save(n) => match select(&results, n) {
                Some(v) => {
                    let mut saved = load_saved();
                    let msg = if add_saved(&mut saved, v) { "saved" } else { "already saved" };
                    match store_saved(&saved) {
                        Ok(()) => {
                            let name = v.title.strip_prefix("Album - ").unwrap_or(&v.title);
                            println!("{msg}: {name}");
                            // albums are browse pages: download their tracks into audio/<album>/
                            let tracks = if is_browse(v) { fetch(&v.url, 100).unwrap_or_default() } else { vec![v.clone()] };
                            let dir = if is_browse(v) { album_dir(v) } else { audio_dir() };
                            if is_browse(v) && !tracks.is_empty() {
                                let _ = std::fs::create_dir_all(&dir);
                                let _ = std::fs::write(dir.join("tracks.tsv"), tracks.iter().map(|t| video_line(t) + "\n").collect::<String>());
                            }
                            for t in tracks.iter().filter(|t| !is_browse(t) && local_file(&t.id).is_none()) {
                                println!("downloading {}…", t.title);
                                if !download(t, &dir) {
                                    eprintln!("download failed; it will stream instead");
                                }
                            }
                        }
                        Err(e) => eprintln!("can't write {}: {e}", saved_path().display()),
                    }
                }
                None => println!("no result {n}; search first"),
            },
            Cmd::Unsave(n) => match select(&results, n) {
                Some(v) => {
                    let mut saved = load_saved();
                    let before = saved.len();
                    saved.retain(|s| s.id != v.id);
                    if saved.len() < before {
                        // an album's tracks go too, unless saved on their own
                        let tracks = if is_browse(v) { saved_tracks(v).unwrap_or_else(|| fetch(&v.url, 100).unwrap_or_default()) } else { vec![v.clone()] };
                        for t in tracks.iter().filter(|t| !saved.iter().any(|s| s.id == t.id)) {
                            if let Some(f) = local_file(&t.id) {
                                let _ = std::fs::remove_file(f);
                            }
                        }
                        if is_browse(v) {
                            // drop the album folder once empty; rmdir refuses a non-empty one
                            let _ = std::fs::remove_file(album_dir(v).join("tracks.tsv"));
                            let _ = std::fs::remove_dir(album_dir(v));
                        }
                    }
                    match store_saved(&saved) {
                        Ok(()) if saved.len() < before => println!("removed"),
                        Ok(()) => println!("not in your saved list"),
                        Err(e) => eprintln!("can't write {}: {e}", saved_path().display()),
                    }
                }
                None => println!("no result {n}; search first"),
            },
            Cmd::Saved => {
                shown = match load_saved() {
                    s if s.is_empty() => {
                        println!("nothing saved; `save <number>` after a search");
                        false
                    }
                    s => show(&mut results, Ok(s)),
                };
                queue |= shown;
            }
            Cmd::Music => {
                music = !music;
                println!("music mode {}", if music { "on: search YouTube Music; pick an album to open it, `all` plays it" } else { "off" });
            }
            Cmd::All => match play_ids(&results, 0, true) {
                tracks if tracks.is_empty() => println!("nothing to play; search first"),
                tracks => run_mpv(&tracks),
            },
            Cmd::Channel(n) => match select(&results, n).and_then(channel_url) {
                Some(u) => {
                    shown = show(&mut results, fetch(&u, 25));
                    queue |= shown;
                }
                None => println!("no channel for result {n}; search first"),
            },
            Cmd::Open(u) => {
                shown = show(&mut results, fetch(&u, 25));
                queue |= shown;
            }
            Cmd::Back => match stack.pop() {
                Some((r, q)) => {
                    (results, queue) = (r, q);
                    print_list(&results);
                }
                None => println!("nothing to go back to"),
            },
            Cmd::Search(q) => {
                let found = if music { search_music(&q) } else { fetch(&format!("ytsearch10:{q}"), 25) };
                shown = show(&mut results, found);
                if shown {
                    queue = false;
                }
            }
        }
        if shown {
            stack.push(prev);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(id: &str) -> Video {
        Video { id: id.into(), title: "T".into(), duration: "1:00".into(), channel: "C".into(), channel_id: "UC1".into(), url: "".into() }
    }

    #[test]
    fn commands() {
        assert_eq!(parse_command(""), Cmd::Empty);
        assert_eq!(parse_command("   "), Cmd::Empty);
        assert_eq!(parse_command("quit"), Cmd::Quit);
        assert_eq!(parse_command("exit"), Cmd::Quit);
        assert_eq!(parse_command("help"), Cmd::Help);
        assert_eq!(parse_command("?"), Cmd::Help);
        assert_eq!(parse_command("list"), Cmd::List);
        assert_eq!(parse_command(" 3 "), Cmd::Play(3));
        assert_eq!(parse_command("bill evans"), Cmd::Search("bill evans".into()));
        assert_eq!(parse_command("channel 2"), Cmd::Channel(2));
        assert_eq!(parse_command("channel foo"), Cmd::Search("channel foo".into()));
        assert_eq!(parse_command("open https://y/x"), Cmd::Open("https://y/x".into()));
        assert_eq!(parse_command("music"), Cmd::Music);
        assert_eq!(parse_command("all"), Cmd::All);
        assert_eq!(parse_command("-1"), Cmd::Search("-1".into()));
    }

    #[test]
    fn parses_videos() {
        let out = "a\tTitle A\t1:00\tChan A\tNA\nb\tTitle B\t2:00\t\nbad line\n";
        let vs = parse_videos(out);
        assert_eq!(vs.len(), 2);
        assert_eq!(vs[0], Video { id: "a".into(), title: "Title A".into(), duration: "1:00".into(), channel: "Chan A".into(), channel_id: "".into(), url: "".into() });
        assert_eq!(vs[1].channel, "");
        // missing channel field entirely still parses
        assert_eq!(parse_videos("c\tT\t3:00")[0].channel, "");
        assert!(parse_videos("").is_empty());
    }

    #[test]
    fn formats_video() {
        assert_eq!(format_video(0, &v("x"), false), " 1. T [1:00] — C");
        assert_eq!(format_video(9, &v("x"), false), "10. T [1:00] — C");
        let bare = Video { duration: "".into(), channel: "".into(), ..v("x") };
        assert_eq!(format_video(0, &bare, false), " 1. T");
        // album: tag + name without the "Album - " prefix; dim styling wraps the tag and artist
        let mut album = v("MPREb_x");
        album.title = "Album - Ripe".into();
        album.url = "https://music.youtube.com/browse/MPREb_x".into();
        album.duration.clear();
        assert_eq!(format_video(1, &album, false), " 2. [album] Ripe — C");
        assert_eq!(
            format_video(1, &album, true),
            " 2. \x1b[2m[album]\x1b[0m Ripe — \x1b[2mC\x1b[0m"
        );
    }

    #[test]
    fn builds_channel_url() {
        assert_eq!(channel_url(&v("x")).unwrap(), "https://www.youtube.com/channel/UC1/videos");
        let mut no = v("x");
        no.channel_id.clear();
        assert!(channel_url(&no).is_none());
    }

    #[test]
    fn music_urls_and_browse() {
        assert_eq!(music_search_url("bill evans & co", SONGS), format!("https://music.youtube.com/search?q=bill%20evans%20%26%20co&sp={SONGS}"));
        let out = "MPREb_x\tNA\tNA\tNA\tNA\thttps://music.youtube.com/browse/MPREb_x";
        let a = &parse_videos(out)[0];
        assert!(is_browse(a));
        assert_eq!((a.title.as_str(), a.duration.as_str(), a.channel.as_str()), ("NA", "", ""));
        assert_eq!(parse_videos("i\tT\t1:00\tNATO")[0].channel, "NATO");
        assert!(!is_browse(&v("x")));
    }

    #[test]
    fn primary_artist_trims() {
        assert_eq!(primary_artist("Ripe, Lawrence, Brian"), "Ripe");
        assert_eq!(primary_artist("Release - Topic"), "Release");
        assert_eq!(primary_artist("NA"), "");
        assert_eq!(primary_artist(""), "");
    }

    #[test]
    fn builds_m3u() {
        let mut b = v("b");
        b.title = "Two\nLines".into();
        b.channel.clear();
        let text = m3u(&[&v("a"), &b], &[Some("http://direct/a".into()), None]);
        assert_eq!(
            text,
            "#EXTM3U\n#EXTINF:-1,T — C\nhttp://direct/a\n#EXTINF:-1,Two Lines\nhttps://www.youtube.com/watch?v=b\n"
        );
    }

    #[test]
    fn saved_roundtrip_and_dedup() {
        let mut a = v("a");
        a.title = "Tab\there\nnewline".into();
        let line = video_line(&a);
        assert_eq!(line, "a\tTab here newline\t1:00\tC\tUC1\t");
        assert_eq!(parse_videos(&line)[0], Video { title: "Tab here newline".into(), ..a.clone() });
        let mut saved = vec![];
        assert!(add_saved(&mut saved, &a));
        assert!(!add_saved(&mut saved, &a));
        assert_eq!(saved.len(), 1);
        assert_eq!(parse_command("save 2"), Cmd::Save(2));
        assert_eq!(parse_command("unsave 2"), Cmd::Unsave(2));
        assert_eq!(parse_command("saved"), Cmd::Saved);
        assert_eq!(parse_command("save me"), Cmd::Search("save me".into()));
    }

    #[test]
    fn back_parses() {
        assert_eq!(parse_command("back"), Cmd::Back);
    }

    #[test]
    fn play_ids_queue() {
        let mut album = v("album");
        album.url = "https://music.youtube.com/browse/MPREb_x".into();
        let rs = vec![v("a"), album, v("b"), v("c")];
        let ids = |i, q| play_ids(&rs, i, q).iter().map(|v| v.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(0, false), ["a"]);
        assert_eq!(ids(2, true), ["b", "c"]);
        assert_eq!(ids(0, true), ["a", "b", "c"]);
    }

    #[test]
    fn selects_one_based() {
        let rs = vec![v("a"), v("b")];
        assert_eq!(select(&rs, 1).unwrap().id, "a");
        assert_eq!(select(&rs, 2).unwrap().id, "b");
        assert!(select(&rs, 0).is_none());
        assert!(select(&rs, 3).is_none());
        assert!(select(&[], 1).is_none());
    }

    #[test]
    fn builds_args() {
        let s = search_args("ytsearch10:lofi");
        assert_eq!(s.last().unwrap(), "ytsearch10:lofi");
        assert!(s.contains(&"--flat-playlist".to_string()));
        let m = mpv_args("/tmp/q.m3u", "/tmp/c");
        assert_eq!(m.last().unwrap(), "--playlist=/tmp/q.m3u");
        assert!(m.contains(&"--no-video".to_string()));
        assert!(m.contains(&"--input-conf=/tmp/c".to_string()));
        let status = m.iter().find(|a| a.starts_with("--term-status-msg=")).unwrap();
        assert!(status.contains("${playlist-pos-1}/${playlist-count}") && status.contains("${media-title}"));
    }

    #[test]
    fn help_mentions_commands() {
        for w in ["list", "quit", "help"] {
            assert!(HELP.contains(w));
        }
    }
}
