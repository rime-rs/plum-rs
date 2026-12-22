#[macro_use]
mod localization;
mod archive;
mod build_data;
mod conf;
mod download;
mod fetch;
mod files;
mod frontend;
mod legacy;
mod patch;
mod recipe;
mod selector;
mod self_update;
mod target;

use anyhow::{Context, Result, bail};
use clap::{Arg, ArgAction, CommandFactory, FromArgMatches, Parser, ValueEnum};
use std::{
    io::{self, Write},
    path::{Path, PathBuf},
};
use target::{Target, parse_target};

#[derive(Clone, Copy, Debug, ValueEnum)]
enum BuildSet {
    Preset,
    Extra,
    All,
    Minimal,
}

#[derive(Parser, Debug)]
#[command(
    name = "rime-install",
    version,
    disable_help_flag = true,
    disable_version_flag = true
)]
struct Cli {
    #[arg(long, env = "RIME_DIR")]
    rime_dir: Option<PathBuf>,
    #[arg(long, env = "PLUM_DIR")]
    plum_dir: Option<PathBuf>,
    #[arg(long, env = "rime_frontend")]
    rime_frontend: Option<String>,
    #[arg(long)]
    no_update: bool,
    #[arg(long, conflicts_with = "interactive")]
    select: bool,
    #[arg(long)]
    interactive: bool,
    #[arg(long, conflicts_with = "shell_compat")]
    recursive: bool,
    #[arg(long)]
    shell_compat: bool,
    #[arg(long,value_enum,conflicts_with_all=["select","interactive","clean_output"])]
    build: Option<BuildSet>,
    #[arg(long)]
    compile: bool,
    #[arg(long)]
    install_shared: Option<PathBuf>,
    #[arg(long)]
    dist: Option<PathBuf>,
    #[arg(long)]
    source_dir: Option<PathBuf>,
    #[arg(long)]
    clean_output: bool,
    targets: Vec<String>,
}

fn localized_command() -> clap::Command {
    let options = tr!("help-options");
    let mut cmd = Cli::command()
        .about(tr!("help-about"))
        .help_template(format!(
            "{{about-with-newline}}\n{} {{usage}}\n\n{{all-args}}",
            tr!("help-usage")
        ))
        .arg(
            Arg::new("help")
                .short('h')
                .long("help")
                .action(ArgAction::Help)
                .help(tr!("help-help"))
                .help_heading(options.clone()),
        )
        .arg(
            Arg::new("version")
                .short('V')
                .long("version")
                .action(ArgAction::Version)
                .help(tr!("help-version"))
                .help_heading(options.clone()),
        );
    for (id, message) in [
        ("rime_dir", "help-rime-dir"),
        ("plum_dir", "help-plum-dir"),
        ("rime_frontend", "help-frontend"),
        ("no_update", "help-no-update"),
        ("select", "help-select"),
        ("interactive", "help-interactive"),
        ("recursive", "help-recursive"),
        ("shell_compat", "help-shell-compat"),
        ("build", "help-build"),
        ("compile", "help-compile"),
        ("install_shared", "help-install-shared"),
        ("dist", "help-dist"),
        ("source_dir", "help-source-dir"),
        ("clean_output", "help-clean-output"),
    ] {
        cmd = cmd.mut_arg(id, |arg| {
            arg.help(tr!(message))
                .long_help(tr!(message))
                .help_heading(options.clone())
        });
    }
    cmd.mut_arg("targets", |arg| {
        arg.help(tr!("help-targets"))
            .help_heading(tr!("help-arguments"))
    })
}

fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{}", tr!("error-prefix", "error" => format!("{error:#}")));
            std::process::ExitCode::FAILURE
        }
    }
}

fn run() -> Result<()> {
    let matches = localized_command()
        .try_get_matches()
        .unwrap_or_else(|error| {
            if !matches!(
                error.kind(),
                clap::error::ErrorKind::DisplayHelp | clap::error::ErrorKind::DisplayVersion
            ) && localization::language() != localization::Language::English
            {
                eprintln!("{}", tr!("parser-error"));
            }
            error.exit()
        });
    let mut cli = Cli::from_arg_matches(&matches).unwrap_or_else(|error| error.exit());
    if cli.targets.is_empty()
        && !cli.select
        && !cli.interactive
        && cli.build.is_none()
        && !cli.compile
        && cli.install_shared.is_none()
        && cli.dist.is_none()
        && !cli.clean_output
    {
        localized_command().print_help()?;
        println!();
        return Ok(());
    }
    if cli.rime_dir.is_none() {
        cli.rime_dir = std::env::var_os("rime_dir").map(PathBuf::from);
    }
    if cli.plum_dir.is_none() {
        cli.plum_dir = std::env::var_os("plum_dir").map(PathBuf::from);
    }
    cli.no_update |= std::env::var_os("no_update").is_some_and(|s| !s.is_empty());
    if cli.targets == ["plum"] {
        return self_update::update();
    }
    let plum = std::path::absolute(
        cli.plum_dir
            .clone()
            .or_else(frontend::default_plum_dir)
            .context(tr!("cache-missing"))?,
    )?;
    let data_mode = cli.build.is_some()
        || cli.compile
        || cli.install_shared.is_some()
        || cli.dist.is_some()
        || cli.clean_output;
    let output = std::path::absolute(match cli.rime_dir.clone() {
        Some(path) => path,
        None if data_mode => plum.join("output"),
        None => frontend::guess_rime_dir(cli.rime_frontend.as_deref())?
            .context(tr!("output-missing"))?,
    })?;
    println!(
        "{}",
        tr!("directories", "rime" => output.display(), "cache" => plum.display())
    );
    if cli.clean_output {
        return build_data::clean(&output);
    }
    if cli.dist.is_some() && cli.build.is_none() {
        cli.build = Some(BuildSet::All);
    }
    if let Some(set) = cli.build {
        if !cli.targets.is_empty() {
            bail!("{}", tr!("build-conflict"));
        }
        std::fs::create_dir_all(&plum)?;
        let stage = tempfile::tempdir_in(&plum)?;
        let targets = match set {
            BuildSet::Preset => vec![":preset".into()],
            BuildSet::Extra => vec![":extra".into()],
            BuildSet::All => vec![":all".into()],
            BuildSet::Minimal => vec!["essay".into(), "luna-pinyin".into(), "prelude".into()],
        };
        install_targets(&targets, &plum, stage.path(), &cli)?;
        if matches!(set, BuildSet::Minimal) {
            build_data::minimal(stage.path())?;
        }
        if cli.compile {
            build_data::compile(stage.path())?;
        }
        build_data::publish(stage.path(), &output)?;
    } else if cli.compile {
        build_data::compile(&output)?;
    } else if cli.install_shared.is_none() && cli.dist.is_none() {
        let mut targets = cli.targets.clone();
        if cli.select && !cli.shell_compat {
            if targets.is_empty() {
                targets.push(":preset".into());
            }
            let mut candidates = Vec::new();
            for raw in &targets {
                for pkg in resolve_target(parse_target(raw)?, &plum)? {
                    let mut name = pkg.identity.clone();
                    if let Some(branch) = pkg.branch {
                        name.push('@');
                        name.push_str(&branch);
                    }
                    if let Some(recipe) = pkg.recipe {
                        name.push(':');
                        name.push_str(&recipe);
                    }
                    if !pkg.options.is_empty() {
                        if !name.contains(':') {
                            name.push(':');
                        }
                        name.push(':');
                        name.push_str(
                            &pkg.options
                                .into_iter()
                                .map(|(k, v)| format!("{k}={v}"))
                                .collect::<Vec<_>>()
                                .join(","),
                        );
                    }
                    if !candidates.contains(&name) {
                        candidates.push(name);
                    }
                }
            }
            targets = selector::select(
                &candidates,
                &targets,
                &mut io::stdin().lock(),
                &mut io::stdout().lock(),
            )?;
            if targets.is_empty() {
                return Ok(());
            }
        }
        if !cli.interactive || !targets.is_empty() {
            if targets.is_empty() {
                targets.push(":preset".into());
            }
            install_targets(&targets, &plum, &output, &cli)?;
        }
        if cli.interactive {
            loop {
                print!("{} ", tr!("interactive-prompt"));
                io::stdout().flush()?;
                let mut line = String::new();
                if io::stdin().read_line(&mut line)? == 0 {
                    break;
                }
                let line = line.trim();
                if matches!(line, "q" | "quit" | "exit") {
                    break;
                }
                let targets = if line.is_empty() {
                    vec![":preset".into()]
                } else if Path::new(line).is_file() {
                    vec![line.into()]
                } else {
                    line.split_whitespace().map(str::to_string).collect()
                };
                if let Err(error) = install_targets(&targets, &plum, &output, &cli) {
                    eprintln!("{}", tr!("install-failed", "error" => format!("{error:#}")));
                }
            }
        }
    }
    if let Some(destination) = &cli.install_shared {
        build_data::install_shared(&output, &std::path::absolute(destination)?)?;
    }
    if let Some(destination) = &cli.dist {
        build_data::dist(
            &std::path::absolute(cli.source_dir.clone().unwrap_or(std::env::current_dir()?))?,
            &plum,
            &std::path::absolute(destination)?,
        )?;
    }
    Ok(())
}

fn install_targets(targets: &[String], plum: &Path, output: &Path, cli: &Cli) -> Result<()> {
    if cli.shell_compat {
        if cli.select {
            return legacy::run(targets, plum, output, cli.no_update, true);
        }
        for raw in targets {
            if raw == "plum" {
                self_update::update()?;
            } else if let Ok(Target::Archive(source)) = parse_target(raw) {
                archive::install(&source, plum, output, cli.no_update, false)?;
            } else {
                legacy::run(
                    std::slice::from_ref(raw),
                    plum,
                    output,
                    cli.no_update,
                    false,
                )?;
            }
        }
        return Ok(());
    }
    let mut total = 0;
    for raw in targets {
        if raw == "plum" {
            self_update::update()?;
            continue;
        }
        let target = parse_target(raw)?;
        if let Target::Archive(source) = target {
            total += archive::install(&source, plum, output, cli.no_update, cli.recursive)?;
            continue;
        }
        for pkg in resolve_target(target, plum)? {
            let package =
                files::safe_join(&plum.join("package"), &format!("{}/{}", pkg.user, pkg.repo))?;
            fetch::fetch_or_update(&pkg, &package, cli.no_update)?;
            let recipe = if let Some(name) = &pkg.recipe {
                let path = files::safe_join(&package, &format!("{name}.recipe.yaml"))?;
                if !path.is_file() {
                    bail!("{}", tr!("recipe-missing", "path" => path.display()));
                }
                Some(path)
            } else {
                let path = package.join("recipe.yaml");
                path.is_file().then_some(path)
            };
            total += if let Some(file) = recipe {
                recipe::install_named_recipe(&file, &package, output, &pkg.options, &pkg.identity)?
            } else if cli.recursive {
                recipe::install_recursive_files(&package, output)?
            } else {
                recipe::install_default_files(&package, output)?
            };
        }
    }
    println!("{}", tr!("install-completed", "total" => total));
    Ok(())
}

fn resolve_target(target: Target, plum: &Path) -> Result<Vec<target::PackageRef>> {
    let location = match target {
        Target::Package(pkg) => return Ok(vec![pkg]),
        Target::BuiltinConfig(name) => format!("builtin:{name}-packages.conf"),
        Target::PackageList(list) => list.url,
        Target::LocalConfig(path) => path,
        Target::Archive(_) => bail!("{}", tr!("zip-list")),
    };
    conf::load(&location, plum)?
        .into_iter()
        .map(|raw| match parse_target(&raw)? {
            Target::Package(pkg) => Ok(pkg),
            _ => bail!("{}", tr!("conf-target-invalid", "raw" => raw)),
        })
        .collect()
}
