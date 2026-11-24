use std::{path::PathBuf, process::ExitCode};

use clap::{Args, Parser, Subcommand};

#[derive(Parser)]
#[command(version, about)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Render a JSON score as a silent MP4.
    Render(RenderCommand),
}

#[derive(Args)]
struct RenderCommand {
    /// Score JSON file, or - to read from stdin.
    input: PathBuf,
    /// Output MP4 file.
    #[arg(short, long)]
    output: PathBuf,
    /// Replace the output file after rendering succeeds.
    #[arg(long)]
    overwrite: bool,
    /// Hide the progress bar in the video.
    #[arg(long)]
    no_progress_bar: bool,
}

fn main() -> ExitCode {
    let result = match Cli::parse().command {
        Command::Render(command) => run_render(command),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("sandvis: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(not(feature = "render"))]
fn run_render(_: RenderCommand) -> Result<(), String> {
    Err("this build has no renderer. Rebuild SandVis with `--features render`.".to_owned())
}

#[cfg(feature = "render")]
fn run_render(command: RenderCommand) -> Result<(), String> {
    use std::fs::File;
    use std::io::{self, Write};

    use sandvis::{
        IslandOptions, RenderError, RenderOptions, compile_score, render_video_with_options,
    };

    let (source, json) = if command.input.as_os_str() == "-" {
        ("stdin".to_owned(), read_json(io::stdin().lock()))
    } else {
        (
            command.input.display().to_string(),
            File::open(&command.input).and_then(read_json),
        )
    };
    let json = json.map_err(|error| format!("cannot read {source}: {error}"))?;
    let score = compile_score(&json).map_err(|error| format!("{source}: {error}"))?;

    let options = RenderOptions {
        overwrite: command.overwrite,
        quiet: true,
        islands: IslandOptions {
            show_progress_bar: !command.no_progress_bar,
        },
    };
    let output = command.output.display();
    render_video_with_options(&score, &command.output, options).map_err(|error| {
        if !command.overwrite
            && matches!(&error, RenderError::Io(source) if source.kind() == io::ErrorKind::AlreadyExists)
        {
            format!("{output} already exists. Use --overwrite to replace it.")
        } else {
            format!("{output}: {error}")
        }
    })?;
    writeln!(io::stdout().lock(), "{output}").map_err(|error| format!("stdout: {error}"))
}

#[cfg(feature = "render")]
fn read_json(input: impl std::io::Read) -> std::io::Result<String> {
    use std::io::{self, Read};

    // Bound file and pipe reads to the compiler's JSON input limit.
    const MAX_INPUT_BYTES: usize = 16 * 1024 * 1024;
    let mut bytes = Vec::new();
    input
        .take((MAX_INPUT_BYTES + 1) as u64)
        .read_to_end(&mut bytes)?;
    if bytes.len() > MAX_INPUT_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "JSON input exceeds 16 MiB",
        ));
    }
    String::from_utf8(bytes).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}
