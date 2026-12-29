<p align="center"><img src="logo.svg" alt="earbud logo" width="96"></p>

# earbud

[![CI](https://github.com/jaredforth/earbud/actions/workflows/ci.yml/badge.svg)](https://github.com/jaredforth/earbud/actions/workflows/ci.yml)
[![coverage](.github/coverage.svg)](.github/workflows/ci.yml)

Search and listen to YouTube from the terminal. A small REPL over
[`yt-dlp`](https://github.com/yt-dlp/yt-dlp) (search) and [`mpv`](https://mpv.io) (audio-only playback).

## Install

    brew install yt-dlp mpv
    cargo install --path .

## Use

    $ earbud
    earbud> bill evans beautiful love
     1. Beautiful Love ... [5:09] — Bill Evans
     2. ...
    earbud> 1
    ▶ Beautiful Love ... [5:09]
    00:00:12 / 00:05:09

| Input    | Action                          |
|----------|---------------------------------|
| `<text>` | search YouTube (top 10)         |
| `<n>`    | play result *n*, audio only     |
| `list`   | show the last results           |
| `channel <n>` | list result *n*'s channel uploads |
| `open <url>`  | list a channel or playlist URL |
| `save <n>` / `unsave <n>` | add/remove result *n* in your saved list |
| `saved`  | show the saved list (pick a track to queue the rest) |
| `music`  | toggle YouTube Music mode       |
| `all`    | play every result in order      |
| `help`   | show help                       |
| `quit`   | exit (`exit`, ctrl-d also work) |

While playing: `space` pauses, `q` stops and returns to the prompt.
Ctrl-C during playback also exits `earbud`; use `q`.

## Saved list

`save <n>` stores a song, video or album in `~/.earbud/saved.tsv` (override with `$EARBUD_SAVED`);
`saved` lists it. The file is plain tab-separated text, one entry per line.
Saved songs and videos are also downloaded to `audio/` beside it, as `<title> [<id>].<ext>`, and played from there
(`unsave` deletes the file). Saving an album downloads all its tracks into a folder named after the album.
Downloaded songs and albums play with no network: `saved`, then pick one.

## Music mode

`music` switches the prompt to `music>` and searches YouTube Music. Results are
songs and albums; pick an album to list its tracks, then `all` plays it through.
Artist pages are hidden: yt-dlp can't list them.

## Test

    cargo test

Unit tests cover parsing, formatting and argument building. `tests/repl.rs` runs the
real binary against stub `yt-dlp`/`mpv` scripts (and a pty for Ctrl-C), so line
coverage is 100%.

## License

[GPL-3.0-only](LICENSE). Copyleft: derivatives must stay free under the same terms.
