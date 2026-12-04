use rustyline::{error::ReadlineError, DefaultEditor};
use std::process::Command;

#[derive(Debug, PartialEq)]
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
    Search(String),
}

const HELP: &str = "<text>  search YouTube\n<number>  play that result (audio only)\nlist     show last results\nchannel <number>  list that result's channel uploads\nopen <url>  list a channel or playlist URL\nmusic    toggle YouTube Music mode (songs, albums, artists)\nall      play every result in order (e.g. a whole album)\nhelp     this help\nquit     exit (or ctrl-d)\nWhile playing: space pauses, left/right arrows go to the previous/next track, q stops.\nPicking a track from an album, channel or playlist queues the rest of the list.";

fn parse_command(line: &str) -> Cmd {
    let line = line.trim();
    match line {
        "" => Cmd::Empty,
        "quit" | "exit" => Cmd::Quit,
        "help" | "?" => Cmd::Help,
        "list" => Cmd::List,
        "music" => Cmd::Music,
        "all" => Cmd::All,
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

fn format_video(i: usize, v: &Video) -> String {
    let dur = if v.duration.is_empty() { String::new() } else { format!(" [{}]", v.duration) };
    let chan = if v.channel.is_empty() { String::new() } else { format!(" — {}", v.channel) };
    format!("{:>2}. {}{dur}{chan}", i + 1, v.title)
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

/// YouTube Music search page; yt-dlp lists songs, albums and artists from it.
fn music_search_url(q: &str) -> String {
    let enc: String = q
        .bytes()
        .map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect();
    format!("https://music.youtube.com/search?q={enc}")
}

fn is_browse(v: &Video) -> bool {
    v.url.contains("/browse/")
}

/// Ids to play for pick `i`: just that one, or (queue) it and everything after it.
fn play_ids(results: &[Video], i: usize, queue: bool) -> Vec<&str> {
    let end = if queue { results.len() } else { i + 1 };
    results[i..end].iter().filter(|v| !is_browse(v)).map(|v| v.id.as_str()).collect()
}

fn mpv_args(ids: &[&str], input_conf: &str) -> Vec<String> {
    let mut a: Vec<String> = vec![
        "--no-video".into(),
        "--ytdl-format=bestaudio".into(),
        "--msg-level=all=no,statusline=status".into(),
        "--term-playing-msg=".into(),
        "--term-status-msg=${playlist-pos-1}/${playlist-count}  ${time-pos} / ${duration}".into(),
        format!("--input-conf={input_conf}"),
    ];
    a.extend(ids.iter().map(|id| format!("https://www.youtube.com/watch?v={id}")));
    a
}

// Process glue below: thin wrappers, exercised by hand rather than unit tests.
fn fetch(target: &str) -> Result<Vec<Video>, String> {
    let out = Command::new("yt-dlp")
        .args(search_args(target))
        .output()
        .map_err(|e| format!("can't run yt-dlp (brew install yt-dlp): {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    let mut vs = parse_videos(&String::from_utf8_lossy(&out.stdout));
    // ponytail: artist pages have no tab yt-dlp can list, so music mode shows songs and albums only; ytmusicapi would add artists
    vs.retain(|v| !is_browse(v) || v.id.starts_with("MPREb_"));
    resolve_titles(&mut vs);
    Ok(vs)
}

/// Music search returns albums/artists without titles; look each up (in parallel).
fn resolve_titles(vs: &mut [Video]) {
    let jobs: Vec<_> = vs
        .iter()
        .enumerate()
        .filter(|(_, v)| v.title == "NA")
        .map(|(i, v)| {
            let u = v.url.clone();
            (i, std::thread::spawn(move || title_of(&u)))
        })
        .collect();
    for (i, job) in jobs {
        let t = job.join().unwrap_or_default();
        let v = &mut vs[i];
        v.title = if t.is_empty() { v.id.clone() } else { t };
    }
}

fn title_of(url: &str) -> String {
    let out = Command::new("yt-dlp").args(["--flat-playlist", "-I1", "--print", "%(playlist_title)s", url]).output();
    let t = out.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
    na(t.trim_end_matches(" - Videos"))
}

fn channel_url(v: &Video) -> Option<String> {
    (!v.channel_id.is_empty()).then(|| format!("https://www.youtube.com/channel/{}/videos", v.channel_id))
}

fn play(v: &Video, ids: &[&str]) {
    println!("▶ {} [{}]", v.title, v.duration);
    run_mpv(ids);
}

fn run_mpv(ids: &[&str]) {
    // arrows skip tracks instead of seeking
    let conf = std::env::temp_dir().join("earbud-input.conf");
    let _ = std::fs::write(&conf, "LEFT playlist-prev\nRIGHT playlist-next\n");
    if let Err(e) = Command::new("mpv").args(mpv_args(ids, &conf.display().to_string())).status() {
        eprintln!("can't run mpv (brew install mpv): {e}");
    }
}

/// Replaces `results` and prints them; false if nothing was found.
fn show(results: &mut Vec<Video>, target: &str) -> bool {
    match fetch(target) {
        Ok(r) if r.is_empty() => println!("no results"),
        Ok(r) => {
            *results = r;
            results.iter().enumerate().for_each(|(i, v)| println!("{}", format_video(i, v)));
            return true;
        }
        Err(e) => eprintln!("{e}"),
    }
    false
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
    let mut queue = false; // true when results are an album/channel/playlist, not a search
    println!("\x1b[31m(▶)\x1b[0m earbud — type to search, number to play, help for more");
    loop {
        let line = match rl.readline(if music { "music> " } else { "earbud> " }) {
            Ok(l) => l,
            Err(ReadlineError::Interrupted) => continue,
            Err(_) => break,
        };
        let _ = rl.add_history_entry(line.trim());
        match parse_command(&line) {
            Cmd::Empty => {}
            Cmd::Quit => break,
            Cmd::Help => println!("{HELP}"),
            Cmd::List => results.iter().enumerate().for_each(|(i, v)| println!("{}", format_video(i, v))),
            Cmd::Play(n) => match select(&results, n) {
                Some(v) if is_browse(v) => {
                    let u = v.url.clone();
                    queue |= show(&mut results, &u);
                }
                Some(v) => play(v, &play_ids(&results, n - 1, queue)),
                None => println!("no result {n}; search first"),
            },
            Cmd::Music => {
                music = !music;
                println!("music mode {}", if music { "on: search YouTube Music; pick an album to open it, `all` plays it" } else { "off" });
            }
            Cmd::All => match play_ids(&results, 0, true) {
                ids if ids.is_empty() => println!("nothing to play; search first"),
                ids => run_mpv(&ids),
            },
            Cmd::Channel(n) => match select(&results, n).and_then(channel_url) {
                Some(u) => queue = show(&mut results, &u) || queue,
                None => println!("no channel for result {n}; search first"),
            },
            Cmd::Open(u) => queue = show(&mut results, &u) || queue,
            Cmd::Search(q) => {
                let target = if music { music_search_url(&q) } else { format!("ytsearch10:{q}") };
                if show(&mut results, &target) {
                    queue = false;
                }
            }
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
        assert_eq!(format_video(0, &v("x")), " 1. T [1:00] — C");
        assert_eq!(format_video(9, &v("x")), "10. T [1:00] — C");
        let bare = Video { duration: "".into(), channel: "".into(), ..v("x") };
        assert_eq!(format_video(0, &bare), " 1. T");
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
        assert_eq!(music_search_url("bill evans & co"), "https://music.youtube.com/search?q=bill%20evans%20%26%20co");
        let out = "MPREb_x\tNA\tNA\tNA\tNA\thttps://music.youtube.com/browse/MPREb_x";
        let a = &parse_videos(out)[0];
        assert!(is_browse(a));
        assert_eq!((a.title.as_str(), a.duration.as_str(), a.channel.as_str()), ("NA", "", ""));
        assert_eq!(parse_videos("i\tT\t1:00\tNATO")[0].channel, "NATO");
        assert!(!is_browse(&v("x")));
    }

    #[test]
    fn play_ids_queue() {
        let mut album = v("album");
        album.url = "https://music.youtube.com/browse/MPREb_x".into();
        let rs = vec![v("a"), album, v("b"), v("c")];
        assert_eq!(play_ids(&rs, 0, false), ["a"]);
        assert_eq!(play_ids(&rs, 2, true), ["b", "c"]);
        assert_eq!(play_ids(&rs, 0, true), ["a", "b", "c"]);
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
        let m = mpv_args(&["abc", "def"], "/tmp/c");
        assert_eq!(m[m.len() - 2], "https://www.youtube.com/watch?v=abc");
        assert_eq!(m.last().unwrap(), "https://www.youtube.com/watch?v=def");
        assert!(m.contains(&"--no-video".to_string()));
        assert!(m.contains(&"--input-conf=/tmp/c".to_string()));
        assert!(m.iter().any(|a| a.starts_with("--term-status-msg=") && a.contains("${playlist-pos-1}/${playlist-count}")));
    }

    #[test]
    fn help_mentions_commands() {
        for w in ["list", "quit", "help"] {
            assert!(HELP.contains(w));
        }
    }
}
