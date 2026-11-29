use std::{path::PathBuf, process::ExitCode};

use clap::builder::{PossibleValuesParser, TypedValueParser};
use clap::{Args, Parser, Subcommand};

#[derive(Parser)]
#[command(version, about)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Render a score as a silent MP4.
    Render(RenderCommand),
    /// Render one frame of a score as a PNG.
    Preview(PreviewCommand),
}

#[derive(Args)]
struct RenderCommand {
    #[command(flatten)]
    render: RenderArgs,
    /// Start time in seconds. Defaults to the start of the score.
    #[arg(long, allow_negative_numbers = true)]
    start: Option<f64>,
    /// Exclusive end time in seconds. Defaults to the end of the score.
    #[arg(long, allow_negative_numbers = true)]
    end: Option<f64>,
}

#[derive(Args)]
struct PreviewCommand {
    #[command(flatten)]
    render: RenderArgs,
    /// Time in seconds at which to preview the score.
    #[arg(long, default_value_t = 0.0, allow_negative_numbers = true)]
    at: f64,
}

#[derive(Args)]
struct RenderArgs {
    /// Score JSON or YAML file, or - to read from stdin.
    input: PathBuf,
    /// Output file.
    #[arg(short, long)]
    output: PathBuf,
    /// Replace the output file after rendering succeeds.
    #[arg(long)]
    overwrite: bool,
    /// Hide the score title in the video.
    #[arg(long)]
    no_title: bool,
    /// Hide the numbers on sandwich tiles.
    #[arg(long)]
    no_tile_labels: bool,
    /// Show the progress bar in the video.
    #[arg(long)]
    show_progress_bar: bool,
    /// Show the current scene's tempo in the video.
    #[arg(long)]
    show_tempo: bool,
    /// Show the current scene's unit length in the video.
    #[arg(long)]
    show_unit: bool,
    /// JSON or YAML file with render settings.
    #[arg(long)]
    config: Option<PathBuf>,
    /// Output resolution preset.
    #[arg(long, value_parser = ["1280x720", "1920x1080", "2560x1440", "3840x2160"])]
    resolution: Option<String>,
    /// Output frame rate in frames per second.
    #[arg(long, value_parser = PossibleValuesParser::new(["24", "25", "30", "50", "60"]).map(|fps| fps.parse::<usize>().unwrap()))]
    fps: Option<usize>,
}

fn main() -> ExitCode {
    let result = run_render(Cli::parse().command);
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("sandvis: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(not(feature = "render"))]
fn run_render(_: Command) -> Result<(), String> {
    Err("this build has no renderer. Rebuild SandVis with `--features render`.".to_owned())
}

#[cfg(feature = "render")]
fn run_render(command: Command) -> Result<(), String> {
    use std::fs::File;
    use std::io::{self, Write};

    use sandvis::{
        RenderError, RenderOptions, VideoTimeRange, compile_score, compile_score_yaml,
        render_preview, render_video,
    };

    enum Output {
        Video(Option<VideoTimeRange>),
        Preview(f64),
    }
    let (command, output_mode) = match command {
        Command::Render(RenderCommand { render, start, end }) => {
            let range = (start.is_some() || end.is_some()).then_some(VideoTimeRange {
                start: start.unwrap_or(0.0),
                end,
            });
            (render, Output::Video(range))
        }
        Command::Preview(PreviewCommand { render, at }) => (render, Output::Preview(at)),
    };

    let read_from_stdin = command.input.as_os_str() == "-";
    if command.overwrite
        && let Ok(output) = command.output.canonicalize()
    {
        for (source, label) in [
            (
                (!read_from_stdin).then_some(command.input.as_path()),
                "input score",
            ),
            (command.config.as_deref(), "render config"),
        ] {
            if let Some(source) = source
                && source.canonicalize().is_ok_and(|path| path == output)
            {
                return Err(format!(
                    "{}: output would overwrite the {label} ({})",
                    command.output.display(),
                    source.display()
                ));
            }
        }
    }

    let mut options: RenderOptions = if let Some(path) = command.config {
        let config = File::open(&path)
            .and_then(read_input)
            .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
        parse_render_config(&config, is_yaml_path(&path))
            .map_err(|error| format!("{}: {error}", path.display()))?
    } else {
        RenderOptions::default()
    };
    if let Some(resolution) = command.resolution {
        options.resolution = resolution.parse().map_err(str::to_owned)?;
    }
    if let Some(fps) = command.fps {
        options.fps = fps;
    }
    options.overwrite = command.overwrite;
    options.quiet = true;
    if command.no_title {
        options.islands.title.show = false;
    }
    if command.no_tile_labels {
        options.islands.sandwich.show_tile_labels = false;
    }
    if command.show_progress_bar {
        options.islands.progress_bar.show = true;
    }
    if command.show_tempo {
        options.islands.tempo_unit.show_tempo = true;
    }
    if command.show_unit {
        options.islands.tempo_unit.show_unit = true;
    }

    let (source, input) = if read_from_stdin {
        ("stdin".to_owned(), read_input(io::stdin().lock()))
    } else {
        (
            command.input.display().to_string(),
            File::open(&command.input).and_then(read_input),
        )
    };
    let input = input.map_err(|error| format!("cannot read {source}: {error}"))?;
    let yaml = if read_from_stdin {
        // Check syntax independently so a JSON score with invalid fields stays JSON.
        serde_json::from_str::<&serde_json::value::RawValue>(&input).is_err()
    } else {
        is_yaml_path(&command.input)
    };
    let score = if yaml {
        compile_score_yaml(&input)
    } else {
        compile_score(&input)
    }
    .map_err(|error| format!("{source}: {error}"))?;

    let output = command.output.display();
    let result = match output_mode {
        Output::Preview(seconds) => render_preview(&score, &command.output, seconds, options),
        Output::Video(range) => {
            options.video_range = range;
            render_video(&score, &command.output, options)
        }
    };
    result.map_err(|error| {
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
fn is_yaml_path(path: &std::path::Path) -> bool {
    path.extension().is_some_and(|extension| {
        extension.eq_ignore_ascii_case("yaml") || extension.eq_ignore_ascii_case("yml")
    })
}

#[cfg(feature = "render")]
fn parse_render_config(config: &str, yaml: bool) -> Result<sandvis::RenderOptions, String> {
    let mapping = if yaml {
        "a YAML mapping"
    } else {
        "a JSON object"
    };
    let value: serde_json::Value = if yaml {
        serde_saphyr::from_str_with_options(
            config,
            serde_saphyr::options! {
                strict_booleans: true,
                non_finite_float_policy: serde_saphyr::NonFiniteFloatPolicy::Reject,
            },
        )
        .map_err(|error| format!("YAML: {error}"))?
    } else {
        if !config.trim_start().starts_with('{') {
            return Err(format!("render config must be {mapping}"));
        }
        serde_json::from_str(config).map_err(|error| error.to_string())?
    };
    if !value.is_object() {
        return Err(format!("render config must be {mapping}"));
    }
    if value.get("canvas").is_some_and(|value| !value.is_object()) {
        return Err(format!("canvas must be {mapping}"));
    }
    if let Some(islands) = value.get("islands") {
        let islands = islands
            .as_object()
            .ok_or_else(|| format!("islands must be {mapping}"))?;
        for key in ["title", "tempo_unit", "progress_bar", "sandwich"] {
            if islands.get(key).is_some_and(|value| !value.is_object()) {
                return Err(format!("islands.{key} must be {mapping}"));
            }
        }
    }

    if yaml {
        // serde-saphyr already rejected duplicate mapping keys when reading the value.
        serde_json::from_value(value).map_err(|error| format!("YAML: {error}"))
    } else {
        // Parse the original JSON so duplicate keys remain visible to Serde.
        serde_json::from_str(config).map_err(|error| error.to_string())
    }
}

#[cfg(feature = "render")]
fn read_input(input: impl std::io::Read) -> std::io::Result<String> {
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
            "input exceeds 16 MiB",
        ));
    }
    String::from_utf8(bytes).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}
