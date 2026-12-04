use rustyline::{error::ReadlineError, DefaultEditor};
use std::process::Command;

struct Video {
    id: String,
    title: String,
    duration: String,
    channel: String,
}

const HELP: &str = "<text>  search YouTube\n<number>  play that result (audio only)\nlist     show last results\nhelp     this help\nquit     exit (or ctrl-d)\nWhile playing: space pauses, q stops.";

fn search(query: &str) -> Result<Vec<Video>, String> {
    let out = Command::new("yt-dlp")
        .args(["--flat-playlist", "--print", "%(id)s\t%(title)s\t%(duration_string)s\t%(channel)s"])
        .arg(format!("ytsearch10:{query}"))
        .output()
        .map_err(|e| format!("can't run yt-dlp (brew install yt-dlp): {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    Ok(String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| {
            let mut f = l.split('\t');
            Some(Video {
                id: f.next()?.into(),
                title: f.next()?.into(),
                duration: f.next()?.into(),
                channel: f.next().unwrap_or("").into(),
            })
        })
        .collect())
}

fn play(v: &Video) {
    println!("▶ {} [{}]", v.title, v.duration);
    let url = format!("https://www.youtube.com/watch?v={}", v.id);
    match Command::new("mpv").args(["--no-video", "--ytdl-format=bestaudio", "--msg-level=all=no,statusline=status", "--term-playing-msg=", "--term-status-msg=${time-pos} / ${duration}", &url]).status() {
        Ok(_) => {}
        Err(e) => eprintln!("can't run mpv (brew install mpv): {e}"),
    }
}

fn show(results: &[Video]) {
    for (i, v) in results.iter().enumerate() {
        println!("{:>2}. {} [{}] — {}", i + 1, v.title, v.duration, v.channel);
    }
}

fn main() {
    let mut rl = DefaultEditor::new().expect("terminal");
    let mut results: Vec<Video> = vec![];
    println!("ytp — type to search, number to play, help for more");
    loop {
        let line = match rl.readline("ytp> ") {
            Ok(l) => l,
            Err(ReadlineError::Interrupted) => continue,
            Err(_) => break,
        };
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let _ = rl.add_history_entry(line);
        match line {
            "quit" | "exit" => break,
            "help" | "?" => println!("{HELP}"),
            "list" => show(&results),
            _ => {
                if let Ok(n) = line.parse::<usize>() {
                    match results.get(n.wrapping_sub(1)) {
                        Some(v) => play(v),
                        None => println!("no result {n}; search first"),
                    }
                } else {
                    match search(line) {
                        Ok(r) if r.is_empty() => println!("no results"),
                        Ok(r) => {
                            results = r;
                            show(&results);
                        }
                        Err(e) => eprintln!("{e}"),
                    }
                }
            }
        }
    }
}
