use clap::Parser;
use std::collections::HashSet;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

#[derive(Parser)]
#[command(
    name = "formattable",
    version,
    about = "Align tab-separated records into readable tables"
)]
struct Args {
    #[arg(
        long,
        value_name = "NAMES",
        help = "Select and reorder comma-separated header names"
    )]
    fields: Option<String>,

    #[arg(
        long,
        value_name = "WIDTH",
        value_parser = parse_width,
        help = "Limit cell widths to at least 2 characters, including the ellipsis"
    )]
    max_width: Option<usize>,

    #[arg(long, help = "Suppress the header and its separator")]
    no_header: bool,

    #[arg(
        value_name = "FILE",
        help = "Read a UTF-8 file, or use standard input when omitted or set to -"
    )]
    input: Option<PathBuf>,
}

fn parse_width(value: &str) -> Result<usize, String> {
    match value.parse::<usize>() {
        Ok(width) if width >= 2 => Ok(width),
        _ => Err("width must be an integer of at least 2".to_owned()),
    }
}

fn shorten(value: &str, limit: Option<usize>) -> String {
    match limit {
        Some(width) if value.chars().count() > width => {
            let mut shortened: String = value.chars().take(width - 1).collect();
            shortened.push('…');
            shortened
        }
        _ => value.to_owned(),
    }
}

fn append_row(output: &mut String, cells: &[String], widths: &[usize]) {
    for (index, cell) in cells.iter().enumerate() {
        output.push_str(cell);
        if index + 1 < cells.len() {
            for _ in cell.chars().count()..widths[index] {
                output.push(' ');
            }
            output.push_str("  ");
        }
    }
    output.push('\n');
}

fn format_table(
    input: &str,
    fields: Option<&str>,
    max_width: Option<usize>,
    no_header: bool,
) -> Result<String, String> {
    if max_width.is_some_and(|width| width < 2) {
        return Err("width must be at least 2".to_owned());
    }

    let input = input.strip_prefix('\u{feff}').unwrap_or(input);
    let mut lines = input.lines();
    let first = lines
        .next()
        .ok_or("input is empty; expected column names")?;
    let headers: Vec<&str> = first.split('\t').collect();
    let mut seen = HashSet::new();
    for header in &headers {
        if header.trim().is_empty() {
            return Err("column names must not be empty".to_owned());
        }
        if !seen.insert(*header) {
            return Err(format!("duplicate header {header:?}"));
        }
    }

    let selected: Vec<usize> = match fields {
        Some(names) => names
            .split(',')
            .map(|name| {
                let name = name.trim();
                if name.is_empty() {
                    return Err("field names must not be empty".to_owned());
                }
                headers
                    .iter()
                    .position(|header| *header == name)
                    .ok_or_else(|| format!("unknown field {name:?}"))
            })
            .collect::<Result<_, _>>()?,
        None => (0..headers.len()).collect(),
    };

    let header_cells: Vec<String> = selected
        .iter()
        .map(|&index| shorten(headers[index], max_width))
        .collect();
    let mut widths: Vec<usize> = header_cells
        .iter()
        .map(|cell| cell.chars().count())
        .collect();
    let mut rows = Vec::new();

    for (index, line) in lines.enumerate() {
        let cells: Vec<&str> = line.split('\t').collect();
        if cells.len() != headers.len() {
            return Err(format!(
                "record {} has {} fields; expected {}",
                index + 2,
                cells.len(),
                headers.len()
            ));
        }
        let row: Vec<String> = selected
            .iter()
            .map(|&column| shorten(cells[column], max_width))
            .collect();
        for (width, cell) in widths.iter_mut().zip(&row) {
            *width = (*width).max(cell.chars().count());
        }
        rows.push(row);
    }

    let mut output = String::new();
    if !no_header {
        append_row(&mut output, &header_cells, &widths);
        for (index, width) in widths.iter().enumerate() {
            if index > 0 {
                output.push_str("  ");
            }
            output.push_str(&"-".repeat(*width));
        }
        output.push('\n');
    }
    for row in rows {
        append_row(&mut output, &row, &widths);
    }
    Ok(output)
}

fn run(args: Args) -> Result<(), String> {
    let input = match args.input.as_deref() {
        Some(path) if path != Path::new("-") => fs::read_to_string(path)
            .map_err(|error| format!("cannot read {} as UTF-8: {error}", path.display()))?,
        _ => {
            let mut input = String::new();
            io::stdin()
                .read_to_string(&mut input)
                .map_err(|error| format!("cannot read standard input as UTF-8: {error}"))?;
            input
        }
    };
    let output = format_table(
        &input,
        args.fields.as_deref(),
        args.max_width,
        args.no_header,
    )?;
    io::stdout()
        .lock()
        .write_all(output.as_bytes())
        .map_err(|error| format!("cannot write table: {error}"))
}

fn main() -> ExitCode {
    match run(Args::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selects_columns_and_limits_long_values() {
        let input = "Name\tStatus\tCount\nalpha\tready\t3\nbeta\tawaiting review\t7\n";
        let output = format_table(input, Some("Name,Status"), Some(12), false).unwrap();
        assert_eq!(
            output,
            "Name   Status\n-----  ------------\nalpha  ready\nbeta   awaiting re…\n"
        );
        let reordered = format_table(input, Some("Count,Name"), None, true).unwrap();
        assert_eq!(reordered, "3      alpha\n7      beta\n");
    }

    #[test]
    fn rejects_malformed_records_and_column_selections() {
        assert_eq!(
            format_table("Name\tStatus\nalpha\tready\textra\n", None, None, false),
            Err("record 2 has 3 fields; expected 2".to_owned())
        );
        assert_eq!(
            format_table("Name\tName\n", None, None, false),
            Err("duplicate header \"Name\"".to_owned())
        );
        assert_eq!(
            format_table("Name\nalpha\n", Some("Status"), None, false),
            Err("unknown field \"Status\"".to_owned())
        );
        assert!(format_table("Name\n", Some(""), None, false).is_err());
        assert!(format_table("", None, None, false).is_err());
        assert!(format_table("Name\n", None, Some(1), false).is_err());
        assert!(parse_width("1").is_err());
        assert!(parse_width("two").is_err());
    }

    #[test]
    fn handles_unicode_crlf_and_empty_cells() {
        assert_eq!(shorten("é猫犬", Some(2)), "é…");
        assert_eq!(shorten("é猫", Some(2)), "é猫");
        assert_eq!(
            format_table("A\tB\r\né\t\r\n", None, None, false).unwrap(),
            "A  B\n-  -\né  \n"
        );
        assert_eq!(format_table("A\n", None, None, true).unwrap(), "");
    }

    #[test]
    fn parses_command_arguments_and_rejects_small_widths() {
        let args = Args::try_parse_from([
            "formattable",
            "--fields",
            "Name,Status",
            "--max-width",
            "12",
            "records.tsv",
        ])
        .unwrap();
        assert_eq!(args.fields.as_deref(), Some("Name,Status"));
        assert_eq!(args.max_width, Some(12));
        assert_eq!(args.input.as_deref(), Some(Path::new("records.tsv")));
        assert!(Args::try_parse_from(["formattable", "--max-width", "1"]).is_err());
    }
}
