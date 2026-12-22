//! A program for the command tests.

use std::io::{Read, Write};
use std::process::Command;
use std::thread::sleep;
use std::time::Duration;

// The children outlive this program on purpose.
#[allow(clippy::zombie_processes)]
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mode = args.first().map(String::as_str).unwrap_or("");
    let file = args.get(1).cloned().unwrap_or_default();
    let me = std::env::current_exe().unwrap();
    let out = &mut std::io::stdout();
    match mode {
        "exit" => {
            println!("one");
            eprintln!("two");
            println!("three");
            std::process::exit(file.parse().unwrap());
        }
        // A child that does not end when asked, then waiting for ever.
        "tree" | "background" => {
            let mut beat = if cfg!(unix) {
                let mut sh = Command::new("sh");
                sh.args(["-c", "trap '' TERM; exec \"$0\" beat \"$1\""])
                    .arg(me)
                    .arg(file);
                sh
            } else {
                let mut child = Command::new(me);
                child.args(["beat", &file]);
                child
            };
            beat.spawn().unwrap();
            println!("started");
            if mode == "tree" {
                sleep(Duration::from_secs(60));
            }
        }
        "beat" => {
            // It ends by itself, so that a failing test leaves nothing behind.
            for _ in 0..600 {
                let mut beats = std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(&file)
                    .unwrap();
                beats.write_all(b".").unwrap();
                sleep(Duration::from_millis(100));
            }
        }
        "read" => {
            let mut input = String::new();
            std::io::stdin().read_to_string(&mut input).unwrap();
            println!("got {}", input.len());
        }
        "env" => {
            for (name, _) in std::env::vars_os() {
                println!("{}", name.to_string_lossy());
            }
        }
        "flood" => {
            let line = [b'x'; 1023];
            for _ in 0..20_000 {
                out.write_all(&line).unwrap();
                out.write_all(b"\n").unwrap();
            }
            println!("the end");
        }
        "bytes" => {
            out.write_all(&[b'a', 0xff, b'b', 0xc3]).unwrap();
            out.flush().unwrap();
            sleep(Duration::from_millis(200));
            out.write_all(&[0xa9, b'\n']).unwrap();
        }
        "colour" => {
            out.write_all(b"\x1b[31mred\x1b").unwrap();
            out.flush().unwrap();
            sleep(Duration::from_millis(200));
            out.write_all(b"[0m \x1b]0;title\x07plain\n").unwrap();
        }
        // A code that never ends, and one with a sign before its letter.
        "codes" => {
            out.write_all(b"before\n\x1b]junk\nafter\n\x1b(B\x1b[mok\n")
                .unwrap();
        }
        _ => std::process::exit(64),
    }
}
