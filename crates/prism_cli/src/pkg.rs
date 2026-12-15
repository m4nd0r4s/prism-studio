//! `prism pkg`: new, pack, install, remove, update, list, publish, link (K1). A thin shell over
//! `prism_studio_core::pkg`; the Studio's Marketplace panel uses the same functions.
//!
//! Exit codes as the rest of `prism`: `0` ok, `2` the command could not run (with the reason).

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::Subcommand;
use prism_studio_core::Project;
use prism_studio_core::pkg::create::new_package;
use prism_studio_core::pkg::install::{self, Op, PkgPlan, apply_files};
use prism_studio_core::pkg::lock::PackageDep;
use prism_studio_core::pkg::{Kind, PkgError, Registry, Version, VersionReq};
use serde_json::json;

#[derive(Subcommand)]
pub enum PkgCommand {
    /// Create a package folder: package.toml, README, CHANGELOG and a folder per kind.
    New {
        /// The folder to create.
        dir: PathBuf,
        /// The package id, `publisher.name`.
        #[arg(long)]
        id: String,
        /// A kind: asset-pack, material-pack, ui-kit, script-library, editor-tool or runtime (repeat for several).
        #[arg(long = "kind", value_name = "KIND")]
        kinds: Vec<String>,
        /// The display name (default: the last part of the id).
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Print the editor extension API (`editor` and `ui`) as a `.goboi` interface: what the language
    /// server reads for completion and hover in an editor tool's scripts.
    Api,
    /// Check a package folder and write its `.prismpkg` archive.
    Pack {
        /// The package folder.
        dir: PathBuf,
        /// Where to write it (default: `<id>-<version>.prismpkg` in the current directory).
        #[arg(long, short)]
        out: Option<PathBuf>,
        #[arg(long)]
        json: bool,
    },
    /// Install a package into the project: by id (`prism.ui-kit-dark`, `prism.ui-kit-dark@^1`),
    /// from a folder or `.prismpkg` (`--path`), or as a linked dev package that is read in place
    /// (`--path DIR --link`). With nothing, bring the machine in line with `prism.lock`.
    Install {
        /// The package id, with an optional requirement: `id` or `id@^1.2`.
        spec: Option<String>,
        /// A package folder or `.prismpkg` file instead of an id.
        #[arg(long, value_name = "DIR|FILE")]
        path: Option<PathBuf>,
        /// With `--path DIR`: read the folder in place, no copy; its edits hot-reload.
        #[arg(long)]
        link: bool,
        /// Say what would change and change nothing.
        #[arg(long)]
        dry_run: bool,
        /// Approve the permissions the package declares (`fs:outside-project`, `net`, `process`,
        /// or `all`); an editor tool runs without the ones that are not approved.
        #[arg(long, value_name = "PERMISSION")]
        allow: Vec<String>,
        /// Confirm that a runtime package runs native code in your game (otherwise it asks, and
        /// without a terminal it refuses).
        #[arg(long, short = 'y')]
        yes: bool,
        /// Do not build the game after a runtime package changed (the generated crate is still written).
        #[arg(long)]
        no_build: bool,
        /// The project (default: the current directory).
        #[arg(long)]
        project: Option<PathBuf>,
        #[arg(long)]
        json: bool,
    },
    /// Link a package folder into the project, read in place (the same as `install --path DIR --link`).
    Link {
        dir: PathBuf,
        /// Confirm that a runtime package runs native code in your game (otherwise it asks, and
        /// without a terminal it refuses).
        #[arg(long, short = 'y')]
        yes: bool,
        /// Do not build the game after a runtime package changed (the generated crate is still written).
        #[arg(long)]
        no_build: bool,
        #[arg(long)]
        project: Option<PathBuf>,
        #[arg(long)]
        json: bool,
    },
    /// Remove a package (and the dependencies nothing else needs).
    Remove {
        id: String,
        #[arg(long)]
        dry_run: bool,
        /// Do not build the game after a runtime package was removed.
        #[arg(long)]
        no_build: bool,
        #[arg(long)]
        project: Option<PathBuf>,
        #[arg(long)]
        json: bool,
    },
    /// Move packages to the newest versions their requirements allow.
    Update {
        /// One package (default: all).
        id: Option<String>,
        #[arg(long)]
        dry_run: bool,
        /// Confirm that a runtime package runs native code in your game (otherwise it asks, and
        /// without a terminal it refuses).
        #[arg(long, short = 'y')]
        yes: bool,
        /// Do not build the game after a runtime package changed (the generated crate is still written).
        #[arg(long)]
        no_build: bool,

        #[arg(long)]
        project: Option<PathBuf>,
        #[arg(long)]
        json: bool,
    },
    /// List the project's packages, or with `--available` the registry's.
    List {
        /// The registry's packages instead of the project's.
        #[arg(long)]
        available: bool,
        /// Filter the registry list by a search text.
        #[arg(long)]
        search: Option<String>,
        /// Filter the registry list by kind.
        #[arg(long)]
        kind: Option<String>,
        /// Filter the registry list by tag.
        #[arg(long)]
        tag: Option<String>,
        #[arg(long)]
        project: Option<PathBuf>,
        #[arg(long)]
        json: bool,
    },
    /// Take a version out of the local registry (`id@version`), to publish it again with other
    /// content while a package is under development.
    Unpublish {
        /// `prism.thing@1.0.0`
        spec: String,
        #[arg(long)]
        local: bool,
        #[arg(long)]
        json: bool,
    },
    /// Publish a package folder to the local registry.
    Publish {
        dir: PathBuf,
        /// Publish to the local registry (`~/.prism`): the only registry there is for now.
        #[arg(long)]
        local: bool,
        #[arg(long)]
        json: bool,
    },
}

type Failure = (PkgError, bool);

/// What the flags of an install, update or removal say beyond the operation.
#[derive(Clone, Copy)]
struct Opts {
    /// `--yes`: a runtime package may run native code in the game.
    yes: bool,
    /// `--no-build`: leave the game's rebuild to the user.
    no_build: bool,
}

fn fail(json: bool, message: &str) -> ExitCode {
    if json {
        println!("{}", json!({ "ok": false, "error": message }));
    } else {
        eprintln!("error: {message}");
    }
    ExitCode::from(2)
}

pub fn run(cmd: PkgCommand) -> ExitCode {
    let (json, result) = match cmd {
        PkgCommand::New {
            dir,
            id,
            kinds,
            name,
            json,
        } => (json, new(&dir, &id, name.as_deref(), &kinds, json)),
        PkgCommand::Api => {
            print!("{}", prism_studio_core::ext::api::goboi());
            return ExitCode::SUCCESS;
        }
        PkgCommand::Pack { dir, out, json } => (json, pack(&dir, out.as_deref(), json)),
        PkgCommand::Install {
            spec,
            path,
            link,
            dry_run,
            allow,
            yes,
            no_build,
            project,
            json,
        } => (
            json,
            install(
                spec,
                path,
                link,
                dry_run,
                &allow,
                Opts { yes, no_build },
                project.as_deref(),
                json,
            ),
        ),
        PkgCommand::Link {
            dir,
            yes,
            no_build,
            project,
            json,
        } => (
            json,
            install(
                None,
                Some(dir),
                true,
                false,
                &[],
                Opts { yes, no_build },
                project.as_deref(),
                json,
            ),
        ),
        PkgCommand::Remove {
            id,
            dry_run,
            no_build,
            project,
            json,
        } => (
            json,
            change(
                &Op::Remove { id },
                dry_run,
                Opts {
                    yes: true,
                    no_build,
                },
                project.as_deref(),
                json,
            )
            .map(drop),
        ),
        PkgCommand::Update {
            id,
            dry_run,
            yes,
            no_build,
            project,
            json,
        } => (
            json,
            change(
                &Op::Update { id },
                dry_run,
                Opts { yes, no_build },
                project.as_deref(),
                json,
            )
            .map(drop),
        ),
        PkgCommand::List {
            available,
            search,
            kind,
            tag,
            project,
            json,
        } => (
            json,
            list(
                available,
                search.as_deref(),
                kind.as_deref(),
                tag.as_deref(),
                project.as_deref(),
                json,
            ),
        ),
        PkgCommand::Publish { dir, local, json } => (json, publish(&dir, local, json)),
        PkgCommand::Unpublish { spec, local, json } => (json, unpublish(&spec, local, json)),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err((e, _)) => fail(json, &e.to_string()),
    }
}

fn other(m: impl Into<String>) -> Failure {
    (PkgError::Other(m.into()), false)
}

fn lift(e: PkgError) -> Failure {
    (e, false)
}

fn kind_of(s: &str) -> Result<Kind, Failure> {
    Kind::from_id(s).ok_or_else(|| {
        other(format!(
            "unknown kind `{s}` (one of {})",
            Kind::ALL.map(Kind::id).join(", ")
        ))
    })
}

fn new(
    dir: &Path,
    id: &str,
    name: Option<&str>,
    kinds: &[String],
    json: bool,
) -> Result<(), Failure> {
    let kinds = kinds
        .iter()
        .map(|k| kind_of(k))
        .collect::<Result<Vec<_>, _>>()?;
    let files = new_package(dir, id, name, &kinds).map_err(lift)?;
    if json {
        println!(
            "{}",
            json!({ "ok": true, "id": id, "dir": dir, "files": files })
        );
    } else {
        println!("Created package `{id}` in {}", dir.display());
        for f in &files {
            println!("  {f}");
        }
        println!(
            "\nNext: put files in it, then `prism pkg publish {} --local`",
            dir.display()
        );
    }
    Ok(())
}

fn pack(dir: &Path, out: Option<&Path>, json: bool) -> Result<(), Failure> {
    let (pkg, bytes) = Registry::pack(dir).map_err(lift)?;
    let m = &pkg.manifest;
    let out = out
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from(format!("{}-{}.prismpkg", m.id, m.version)));
    std::fs::write(&out, &bytes).map_err(|e| lift(PkgError::io(&out, e)))?;
    if json {
        println!(
            "{}",
            json!({ "ok": true, "id": m.id, "version": m.version.to_string(), "hash": pkg.hash, "file": out, "bytes": bytes.len() })
        );
    } else {
        println!(
            "Packed {} {} ({} files, {} bytes) into {}",
            m.id,
            m.version,
            pkg.files,
            bytes.len(),
            out.display()
        );
        println!("  content hash {}", pkg.hash);
    }
    Ok(())
}

fn publish(dir: &Path, local: bool, json: bool) -> Result<(), Failure> {
    if !local {
        return Err(other(
            "there is no remote registry yet: use `prism pkg publish --local`",
        ));
    }
    let mut reg = Registry::open_default().map_err(lift)?;
    let e = reg.publish_local(dir).map_err(lift)?;
    if json {
        println!(
            "{}",
            json!({ "ok": true, "id": e.id, "version": e.version.to_string(), "hash": e.hash, "registry": reg.home() })
        );
    } else {
        println!(
            "Published {} {} to {}",
            e.id,
            e.version,
            reg.home().display()
        );
        println!("  content hash {}", e.hash);
    }
    Ok(())
}

fn unpublish(spec: &str, local: bool, json: bool) -> Result<(), Failure> {
    if !local {
        return Err(other("there is no remote registry: use `--local`"));
    }
    let (id, version) = spec
        .split_once('@')
        .ok_or_else(|| other("give `id@version`, like prism.thing@1.0.0"))?;
    let version: Version = version.parse().map_err(|e| other(format!("{spec}: {e}")))?;
    let mut reg = Registry::open_default().map_err(lift)?;
    reg.unpublish_local(id, &version).map_err(lift)?;
    if json {
        println!(
            "{}",
            json!({ "ok": true, "id": id, "version": version.to_string() })
        );
    } else {
        println!("Removed {id} {version} from {}", reg.home().display());
    }
    Ok(())
}

fn open_project(project: Option<&Path>) -> Result<Project, Failure> {
    Project::open(project.unwrap_or(Path::new("."))).map_err(|e| other(e.to_string()))
}

/// `id` or `id@^1`.
fn parse_spec(spec: &str) -> Result<(String, Option<VersionReq>), Failure> {
    match spec.split_once('@') {
        Some((id, req)) => Ok((
            id.to_string(),
            Some(
                req.parse::<VersionReq>()
                    .map_err(|e| other(format!("{spec}: {e}")))?,
            ),
        )),
        None => Ok((spec.to_string(), None)),
    }
}

#[allow(clippy::too_many_arguments)]
fn install(
    spec: Option<String>,
    path: Option<PathBuf>,
    link: bool,
    dry_run: bool,
    allow: &[String],
    opts: Opts,
    project: Option<&Path>,
    json: bool,
) -> Result<(), Failure> {
    let proj = open_project(project)?;
    let op = match (spec, path) {
        (None, None) => return restore(&proj, dry_run, opts.yes, json),
        (Some(_), Some(_)) => return Err(other("give an id or --path, not both")),
        (Some(spec), None) => {
            if link {
                return Err(other("--link is for --path DIR"));
            }
            let (id, req) = parse_spec(&spec)?;
            Op::Install { id, req }
        }
        (None, Some(path)) => {
            if link {
                if !path.is_dir() {
                    return Err(other(format!(
                        "{}: --link needs a package folder",
                        path.display()
                    )));
                }
                Op::Link { dir: path }
            } else {
                // a folder or an archive goes into the local registry, then is installed exactly
                let mut reg = Registry::open_default().map_err(lift)?;
                let dir = if path.is_file() {
                    let bytes = std::fs::read(&path).map_err(|e| lift(PkgError::io(&path, e)))?;
                    let tmp =
                        std::env::temp_dir().join(format!("prism-pkg-{}", std::process::id()));
                    let _ = std::fs::remove_dir_all(&tmp);
                    Registry::unpack(&bytes, &tmp.join("p")).map_err(lift)?;
                    tmp.join("p")
                } else {
                    path.clone()
                };
                let published = reg.publish_local(&dir);
                if path.is_file() {
                    let _ = std::fs::remove_dir_all(dir.parent().unwrap_or(&dir));
                }
                let e = published.map_err(lift)?;
                Op::Install {
                    id: e.id,
                    req: Some(VersionReq::exact(&e.version)),
                }
            }
        }
    };
    let plan = change(&op, dry_run, opts, Some(proj.root()), json)?;
    if !dry_run && !allow.is_empty() {
        approve(proj.root(), &plan, allow)?;
    }
    Ok(())
}

/// `--allow`: approves the declared permissions of the packages this install brought.
fn approve(root: &Path, plan: &PkgPlan, allow: &[String]) -> Result<(), Failure> {
    let mut wanted = Vec::new();
    for a in allow {
        if a == "all" {
            wanted.extend(prism_studio_core::pkg::Permission::ALL);
        } else {
            wanted.push(
                prism_studio_core::pkg::Permission::from_id(a)
                    .ok_or_else(|| other(format!("unknown permission `{a}`")))?,
            );
        }
    }
    let after = Project::open(root).map_err(|e| other(e.to_string()))?;
    for c in plan.changes.iter().filter(|c| c.to.is_some()) {
        let Some(m) = after.packages().iter().find(|m| m.id == c.id) else {
            continue;
        };
        let Some(man) = &m.manifest else { continue };
        let perms: Vec<_> = man
            .permissions
            .iter()
            .copied()
            .filter(|p| wanted.contains(p))
            .collect();
        if !perms.is_empty() {
            prism_studio_core::ext::settings::approve(root, &c.id, &perms)
                .map_err(|e| other(e.to_string()))?;
            println!(
                "Approved for {}: {}",
                c.id,
                perms.iter().map(|p| p.id()).collect::<Vec<_>>().join(", ")
            );
        }
    }
    Ok(())
}

/// Plans, prints and (unless `--dry-run`) applies one operation. A runtime package must be
/// confirmed first; once it is applied the game is rebuilt (`--no-build` leaves that to you).
fn change(
    op: &Op,
    dry_run: bool,
    opts: Opts,
    project: Option<&Path>,
    json: bool,
) -> Result<PkgPlan, Failure> {
    let proj = open_project(project)?;
    let reg = Registry::open_default().map_err(lift)?;
    let plan = install::plan(&proj, &reg, op).map_err(lift)?;
    if !dry_run {
        confirm_native(&plan, opts.yes, json)?;
        apply_files(&plan.files).map_err(lift)?;
        install::remove_empty_dirs(&plan);
        install::track_project_files(
            &proj,
            &prism_studio_core::kind::KindRegistry::builtin(),
            &plan,
        )
        .map_err(|e| other(e.to_string()))?;
        // link the Gobo modules (with the project as it is now)
        let after = Project::open(proj.root()).map_err(|e| other(e.to_string()))?;
        install::sync_script_links(&after).map_err(lift)?;
    } else if !json {
        for n in &plan.native {
            for l in n.lines() {
                println!("{l}");
            }
        }
    }
    print_plan(&plan, dry_run, json);
    if !dry_run && plan.rebuild {
        rebuild_game(proj.root(), opts.no_build, json)?;
    }
    Ok(plan)
}

/// Runtime packages run native code in the game: say so, with the crate's dependencies, and ask.
fn confirm_native(plan: &PkgPlan, yes: bool, json: bool) -> Result<(), Failure> {
    use std::io::IsTerminal;
    if plan.native.is_empty() {
        return Ok(());
    }
    if !json {
        for n in &plan.native {
            for l in n.lines() {
                println!("{l}");
            }
        }
    }
    if yes {
        return Ok(());
    }
    if !json && std::io::stdin().is_terminal() {
        use std::io::Write;
        print!("Install it? [y/N] ");
        let _ = std::io::stdout().flush();
        let mut line = String::new();
        let _ = std::io::stdin().read_line(&mut line);
        if matches!(line.trim().to_lowercase().as_str(), "y" | "yes") {
            return Ok(());
        }
        return Err(other("not installed: you did not confirm native code"));
    }
    Err(other(format!(
        "{} runs native code in your game: confirm with --yes",
        plan.native
            .iter()
            .map(|n| n.id.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    )))
}

/// After a runtime package changed: the game must opt in (once), then it is built and its schema
/// dumped, so the package's components show in the Studio's Add Component.
fn rebuild_game(root: &Path, no_build: bool, json: bool) -> Result<(), Failure> {
    use prism_studio_core::pkg::native;
    let proj = Project::open(root).map_err(|e| other(e.to_string()))?;
    let has_native = !native::native_packages(proj.packages())
        .map_err(lift)?
        .is_empty();
    if has_native && !native::wiring(root).complete() {
        let w = native::wiring(root);
        if !json {
            eprintln!(
                "note: the game does not use the runtime packages yet ({}{}).",
                if w.dependency {
                    ""
                } else {
                    "no `prism_packages` dependency in Cargo.toml"
                },
                if !w.dependency && !w.plugin_added {
                    "; "
                } else {
                    ""
                },
            );
            eprintln!("{}", native::wiring_hint());
        }
        return Ok(());
    }
    if no_build {
        return Ok(());
    }
    if !json {
        println!("Building the game…");
    }
    let r = prism_studio_core::pkg::rebuild::rebuild(&proj, None)
        .map_err(|e| other(format!("cargo did not start: {e}")))?;
    if json {
        println!(
            "{}",
            json!({ "ok": r.ok, "build": { "ok": r.ok, "errors": r.errors, "schema_types": r.schema_types } })
        );
    } else if r.ok {
        match r.schema_types {
            Some(n) => {
                println!("Built. The game's schema has {n} types (Add Component is up to date).")
            }
            None => {
                println!("Built (the schema was not dumped: the game has no Studio link feature).")
            }
        }
    } else {
        for e in &r.errors {
            eprintln!("{e}");
        }
        return Err(other(format!(
            "the game does not build with this change ({} errors; the first is above)",
            r.errors.len()
        )));
    }
    Ok(())
}

fn print_plan(plan: &PkgPlan, dry_run: bool, json: bool) {
    if json {
        println!(
            "{}",
            json!({
                "ok": true,
                "dry_run": dry_run,
                "label": plan.label,
                "changed": !plan.is_noop(),
                "notes": plan.notes,
                "changes": plan.changes.iter().map(|c| json!({
                    "id": c.id,
                    "from": c.from.as_ref().map(Version::to_string),
                    "to": c.to.as_ref().map(Version::to_string),
                    "linked": c.linked,
                })).collect::<Vec<_>>(),
            })
        );
        return;
    }
    if plan.is_noop() {
        println!("Nothing to change.");
        return;
    }
    println!("{}{}", if dry_run { "Would: " } else { "" }, plan.label);
    for c in &plan.changes {
        println!(
            "  {}{}",
            c.describe(),
            if c.linked { " [linked]" } else { "" }
        );
    }
    // the files that go into (or leave) the project's assets/packages/<id>/
    let wrote = plan
        .files
        .iter()
        .filter(|f| f.path.to_string_lossy().contains("/packages/"))
        .collect::<Vec<_>>();
    let (put, took) = (
        wrote.iter().filter(|f| f.after.is_some()).count(),
        wrote.iter().filter(|f| f.after.is_none()).count(),
    );
    if put > 0 {
        println!("  copies {put} file(s) into the project's assets/packages/");
    }
    if took > 0 {
        println!("  removes {took} file(s) from the project's assets/packages/");
    }
    for n in &plan.notes {
        println!("  note: {n}");
    }
}

/// `prism pkg install` with no argument: every `[packages]` entry is locked, every locked package
/// is in the cache, the script links are made.
fn restore(proj: &Project, dry_run: bool, yes: bool, json: bool) -> Result<(), Failure> {
    let reg = Registry::open_default().map_err(lift)?;
    // what is asked for but not locked yet is installed first
    let lock = prism_studio_core::pkg::Lock::load(proj.root()).map_err(lift)?;
    let missing: Vec<String> = proj
        .manifest()
        .packages
        .iter()
        .filter(|(id, dep)| matches!(dep, PackageDep::Req(_)) && lock.get(id).is_none())
        .map(|(id, _)| id.clone())
        .collect();
    let mut proj = proj.clone();
    for id in &missing {
        let plan = install::plan(
            &proj,
            &reg,
            &Op::Install {
                id: id.clone(),
                req: None,
            },
        )
        .map_err(lift)?;
        if !dry_run {
            confirm_native(&plan, yes, json)?;
            apply_files(&plan.files).map_err(lift)?;
            install::remove_empty_dirs(&plan);
            proj = Project::open(proj.root()).map_err(|e| other(e.to_string()))?;
        }
        print_plan(&plan, dry_run, json);
    }
    let fetched = if dry_run {
        Vec::new()
    } else {
        install::restore(&proj, &reg).map_err(lift)?
    };
    if !dry_run {
        let after = Project::open(proj.root()).map_err(|e| other(e.to_string()))?;
        install::sync_script_links(&after).map_err(lift)?;
        // the generated crate of the runtime packages (it is git-ignored)
        if prism_studio_core::pkg::native::sync(&after).map_err(lift)? && !json {
            println!("Wrote {}", prism_studio_core::pkg::native::GEN_DIR);
        }
    }
    if json {
        println!(
            "{}",
            json!({ "ok": true, "fetched": fetched, "locked": missing })
        );
    } else if fetched.is_empty() && missing.is_empty() {
        println!("Packages are up to date.");
    } else {
        for f in &fetched {
            println!("Restored {f} into the cache");
        }
    }
    Ok(())
}

fn list(
    available: bool,
    search: Option<&str>,
    kind: Option<&str>,
    tag: Option<&str>,
    project: Option<&Path>,
    json: bool,
) -> Result<(), Failure> {
    let reg = Registry::open_default().map_err(lift)?;
    if available {
        let kind = kind.map(kind_of).transpose()?;
        let found = reg.search(search.unwrap_or(""), kind, tag);
        if json {
            let rows: Vec<_> = found
                .iter()
                .map(|s| json!({
                    "id": s.id, "version": s.newest.version.to_string(), "name": s.newest.name,
                    "description": s.newest.description, "kinds": s.newest.kinds.iter().map(|k| k.id()).collect::<Vec<_>>(),
                    "tags": s.newest.tags, "versions": s.versions,
                }))
                .collect();
            println!("{}", json!({ "ok": true, "packages": rows }));
        } else if found.is_empty() {
            println!(
                "No package matches ({}).",
                reg.home().join("registry/index.json").display()
            );
        } else {
            for s in &found {
                let kinds: Vec<&str> = s.newest.kinds.iter().map(|k| k.id()).collect();
                println!(
                    "{} {}  [{}]  {}",
                    s.id,
                    s.newest.version,
                    kinds.join(", "),
                    s.newest.description
                );
            }
        }
        return Ok(());
    }
    let proj = open_project(project)?;
    let out = install::outdated(&proj, &reg);
    let lock = prism_studio_core::pkg::Lock::load(proj.root()).map_err(lift)?;
    if json {
        let rows: Vec<_> = lock
            .packages
            .iter()
            .map(|p| {
                let asked = proj.manifest().packages.get(&p.id).map(PackageDep::describe);
                let newer = out.iter().find(|o| o.id == p.id).map(|o| o.available.to_string());
                json!({ "id": p.id, "version": p.version.to_string(), "asked": asked, "linked": p.path.is_some(),
                        "hash": p.hash, "update": newer })
            })
            .collect();
        println!("{}", json!({ "ok": true, "packages": rows }));
    } else if lock.packages.is_empty() {
        println!("No packages installed.");
    } else {
        for p in &lock.packages {
            let asked = proj
                .manifest()
                .packages
                .get(&p.id)
                .map(|d| format!("  asked {}", d.describe()))
                .unwrap_or_else(|| "  (dependency)".into());
            let newer = out
                .iter()
                .find(|o| o.id == p.id)
                .map(|o| format!("  update available: {}", o.available))
                .unwrap_or_default();
            println!("{} {}{asked}{newer}", p.id, p.version);
        }
    }
    Ok(())
}
