//! The command line; the window is src/bin/window.rs.

use std::process::ExitCode;

use ps5_mods::{Loader, Mode, Owner, Res};

const HELP: &str = "ps5-mods list | status | install <mod> | uninstall <mod> | part <mod> <part id> on|off | roster <id> | fixes on|off | backup-saves";

fn word(mode: Mode) -> &'static str {
    match mode {
        Mode::Off => "off",
        Mode::On => "on",
        Mode::Partly => "partly on",
        Mode::Foreign => "changed by something else",
    }
}

fn list(loader: &Loader) -> Res<()> {
    for (n, name) in loader.mods()?.iter().enumerate() {
        let info = loader.info(name)?;
        println!("  {}. [{}] {} ({})\n     {}", n + 1, word(loader.mode(name)?), info.name, info.version, info.description);
        if let Some(problem) = loader.parts_problem(name) {
            println!("     {problem}");
        }
        if let Some(choice) = loader.roster_choice(name)? {
            let ids: Vec<String> = choice.options.iter().map(|o| format!("{} ({})", o.name, o.id)).collect();
            println!("     Roster: {} of {}", choice.picked, ids.join(", "));
        }
        let (groups, parts) = loader.show_parts(name)?.unwrap_or_default();
        for group in groups {
            println!("     {}", group.name);
            for shown in parts.iter().filter(|shown| shown.part.group == group.id) {
                let word = if !shown.part.ready { "coming later" } else if shown.on { "on" } else { "off" };
                println!("       [{word}] {} ({})", shown.part.name, shown.part.id);
                if let Some(why) = &shown.problem {
                    println!("         Did not start: {why}");
                }
                if let Some(remark) = &shown.remark {
                    println!("         {remark}");
                }
            }
        }
    }
    Ok(())
}

fn status(loader: &Loader) -> Res<()> {
    println!("Game folder: {}", loader.game()?.display());
    for rel in loader.touched()? {
        let (sum, owner) = loader.look(&rel)?;
        let owner = match owner {
            Owner::Original => "original".into(),
            Owner::Mod(name) => name,
            Owner::Unknown => "changed by something else".into(),
            Owner::Missing => "missing".to_string(),
        };
        println!("  {rel}  {sum}  {owner}");
    }
    Ok(())
}

fn switch(loader: &mut Loader, name: &str, on: bool) -> Res<()> {
    let count = if on { loader.install(name)? } else { loader.uninstall(name)? };
    println!("{name} is {}. {count} files or places changed.", if on { "on" } else { "off" });
    Ok(())
}

fn part(loader: &mut Loader, name: &str, id: &str, on: bool) -> Res<()> {
    let along = loader.set_parts(name, &[(id.to_string(), on)].into())?;
    println!("{id} is {}.", if on { "on" } else { "off" });
    for (names, word) in [(along.also_on, "on"), (along.also_off, "off")] {
        if !names.is_empty() {
            println!("Also {word}: {}.", names.join(", "));
        }
    }
    if loader.hold_game_closed().is_err() {
        println!("It counts from the next start of the game.");
    }
    Ok(())
}

fn backup(loader: &mut Loader) -> Res<()> {
    match loader.backup_saves()? {
        Some(folder) => println!("Your saves were backed up: {}", folder.display()),
        None => println!("There are no saves yet."),
    }
    Ok(())
}

fn run(args: &[&str]) -> Res<()> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut loader = Loader::new(exe.parent().unwrap_or(&exe))?;
    match args {
        ["list"] => list(&loader),
        ["status"] => status(&loader),
        ["install", name] => switch(&mut loader, name, true),
        ["uninstall", name] => switch(&mut loader, name, false),
        ["part", name, id, wish @ ("on" | "off")] => part(&mut loader, name, id, *wish == "on"),
        ["roster", id] => loader.choose_roster(id).map(|()| println!("The roster \"{id}\" is picked.")),
        ["motions"] => loader.motions().map(|m| println!("Real motions: {} {}, {} MB", m.state, m.version, m.bytes >> 20)),
        ["motions", "add", path] => loader.add_motions(std::path::Path::new(path)).map(|m| println!("Real motions {}: {}.", m.version, m.state)),
        ["motions", "remove"] => loader.remove_motions().map(|m| println!("Real motions: {}.", m.state)),
        ["fixes", wish @ ("on" | "off")] => loader.set_fixes(*wish == "on").map(|()| println!("The game fixes are {wish}.")),
        ["backup-saves"] => backup(&mut loader),
        _ => Err(HELP.into()),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    if let Err(e) = run(&args) {
        println!("{e}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
