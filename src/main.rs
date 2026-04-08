use std::env;
use std::error::Error;
use std::fmt;
use std::fs;
use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::path::Path;

const HOST: &str = "127.0.0.1";
const PORT: u16 = 9000;

#[derive(Debug)]
struct ProtocolError(String);

impl fmt::Display for ProtocolError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl Error for ProtocolError {}

fn main() {
    if let Err(e) = run() {
        eprintln!("Chyba: {e}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = env::args().collect();

    if args.len() < 2 {
        print_usage();
        return Ok(());
    }

    match args[1].as_str() {
        "list" => cmd_list(),
        "get" => {
            if args.len() != 3 {
                print_usage();
                return Ok(());
            }
            cmd_get(&args[2])
        }
        "upload" => {
            if args.len() < 3 {
                print_usage();
                return Ok(());
            }

            if args[2] == "--stdin" {
                if args.len() < 4 {
                    print_usage();
                    return Ok(());
                }
                let description = args[3..].join(" ");
                cmd_upload_stdin(&description)
            } else {
                if args.len() < 4 {
                    print_usage();
                    return Ok(());
                }
                let file_path = &args[2];
                let description = args[3..].join(" ");
                cmd_upload_file(file_path, &description)
            }
        }
        "delete" => {
            if args.len() != 3 {
                print_usage();
                return Ok(());
            }
            cmd_delete(&args[2])
        }
        _ => {
            print_usage();
            Ok(())
        }
    }
}

fn print_usage() {
    println!("Použitie:");
    println!("  client_hashstore_rust list");
    println!("  client_hashstore_rust get <hash>");
    println!("  client_hashstore_rust upload <subor> <description>");
    println!("  client_hashstore_rust upload --stdin <description>");
    println!("  client_hashstore_rust delete <hash>");
}

fn connect() -> io::Result<TcpStream> {
    TcpStream::connect((HOST, PORT))
}

fn read_line(stream: &mut TcpStream) -> Result<String, Box<dyn Error>> {
    let mut buf = Vec::new();
    let mut byte = [0_u8; 1];

    loop {
        let n = stream.read(&mut byte)?;
        if n == 0 {
            return Err(Box::new(ProtocolError(
                "Server zatvoril spojenie počas čítania riadku".to_string(),
            )));
        }
        if byte[0] == b'\n' {
            break;
        }
        buf.push(byte[0]);
    }

    Ok(String::from_utf8(buf)?.trim_end_matches('\r').to_string())
}

fn read_exact_bytes(stream: &mut TcpStream, len: usize) -> Result<Vec<u8>, Box<dyn Error>> {
    let mut data = vec![0_u8; len];
    stream.read_exact(&mut data)?;
    Ok(data)
}

fn parse_status(line: &str) -> Result<(u16, Vec<&str>), Box<dyn Error>> {
    let parts: Vec<&str> = line.split_whitespace().collect();
    if parts.is_empty() {
        return Err(Box::new(ProtocolError(
            "Prázdna odpoveď servera".to_string(),
        )));
    }

    let code: u16 = parts[0]
        .parse()
        .map_err(|_| ProtocolError(format!("Neplatný status kód: {}", parts[0])))?;

    Ok((code, parts[1..].to_vec()))
}

fn cmd_list() -> Result<(), Box<dyn Error>> {
    let mut stream = connect()?;
    stream.write_all(b"LIST\n")?;
    stream.flush()?;

    let header = read_line(&mut stream)?;
    let (code, tail) = parse_status(&header)?;

    if code != 200 {
        println!("{header}");
        return Ok(());
    }

    if tail.len() < 2 || tail[0] != "OK" {
        return Err(Box::new(ProtocolError(format!(
            "Neočakávaná LIST odpoveď: {header}"
        ))));
    }

    let count: usize = tail[1]
        .parse()
        .map_err(|_| ProtocolError(format!("Neplatný počet položiek: {}", tail[1])))?;

    println!("Počet súborov: {count}");
    for _ in 0..count {
        let item = read_line(&mut stream)?;
        println!("{item}");
    }

    Ok(())
}

fn cmd_get(hash: &str) -> Result<(), Box<dyn Error>> {
    let mut stream = connect()?;
    stream.write_all(format!("GET {hash}\n").as_bytes())?;
    stream.flush()?;

    let header = read_line(&mut stream)?;
    let (code, tail) = parse_status(&header)?;

    if code != 200 {
        println!("{header}");
        return Ok(());
    }

    if tail.len() < 3 || tail[0] != "OK" {
        return Err(Box::new(ProtocolError(format!(
            "Neočakávaná GET odpoveď: {header}"
        ))));
    }

    let length: usize = tail[1]
        .parse()
        .map_err(|_| ProtocolError(format!("Neplatná dĺžka dát: {}", tail[1])))?;
    let description = tail[2..].join(" ");

    let data = read_exact_bytes(&mut stream, length)?;
    let file_name = format!("down_{hash}");
    fs::write(&file_name, &data)?;

    println!("Stiahnuté: {description}");
    println!("Uložené do: {file_name} ({length} bajtov)");
    Ok(())
}

fn cmd_upload_file(file_path: &str, description: &str) -> Result<(), Box<dyn Error>> {
    let data = fs::read(file_path)?;
    let file_name = Path::new(file_path)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(file_path);

    println!("Nahrávam súbor: {file_name} ({}) bajtov", data.len());
    cmd_upload_bytes(&data, description)
}

fn cmd_upload_stdin(description: &str) -> Result<(), Box<dyn Error>> {
    let mut data = Vec::new();
    io::stdin().read_to_end(&mut data)?;

    println!("Nahrávam dáta zo STDIN ({} bajtov)", data.len());
    cmd_upload_bytes(&data, description)
}

fn cmd_upload_bytes(data: &[u8], description: &str) -> Result<(), Box<dyn Error>> {
    let mut stream = connect()?;

    let header = format!("UPLOAD {} {}\n", data.len(), description);
    stream.write_all(header.as_bytes())?;
    stream.write_all(data)?;
    stream.flush()?;

    let response = read_line(&mut stream)?;
    println!("{response}");
    Ok(())
}

fn cmd_delete(hash: &str) -> Result<(), Box<dyn Error>> {
    let mut stream = connect()?;
    stream.write_all(format!("DELETE {hash}\n").as_bytes())?;
    stream.flush()?;

    let response = read_line(&mut stream)?;
    println!("{response}");
    Ok(())
}
