use anyhow::Result;

use own::profile::{self, Profile};
use own::server;
use own::session;

fn usage() -> ! {
    eprintln!("own - isolated anti-detect browser profiles (CLI)\n\n  own serve [--port 8787]\n  own new <name> [--locale de-DE] [--proxy user:pass@host:port] [--url URL]\n  own list | run <n> | stop <n> | fp <n> | rm <n>");
    std::process::exit(2)
}

fn flag(args: &[String], name: &str) -> Option<String> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1).cloned())
}

#[tokio::main]
async fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(|s| s.as_str()).unwrap_or("") {
        "serve" => {
            let port = flag(&args, "--port").and_then(|p| p.parse().ok()).unwrap_or(8787);
            if args.iter().any(|a| a == "--open") {
                std::env::set_var("OWN_OPEN", "1");
            }
            server::serve(port).await?;
        }
        "new" => {
            let name = args.get(1).cloned().unwrap_or_else(|| usage());
            let p = profile::new_profile(
                &name,
                &flag(&args, "--proxy").unwrap_or_default(),
                flag(&args, "--locale").as_deref(),
                &flag(&args, "--url").unwrap_or_else(|| "https://browserleaks.com/canvas".into()),
            )?;
            println!("{}\t{}", p.id, p.name);
        }
        "list" => {
            for p in profile::list()? {
                println!("{}\t{}\t{}", p.id, p.name, p.fingerprint.locale);
            }
        }
        "run" => {
            let p = load(&args)?;
            let rec = std::env::var("OWN_RECORD").is_ok().then(|| own::recorder::begin(&p.id)).transpose()?;
            let mut s = session::start(&p).await?;
            if let Some(dir) = &rec {
                println!("recording -> {}", dir.display());
                let frame = own::stream::new_frame();
                let handle = own::recorder::active(&p.id);
                let port = s.port;
                tokio::spawn(async move {
                    let _ = own::stream::pump(port, frame, handle).await;
                });
            }
            println!("{} running on {}", p.id, s.port);
            while s.alive().await {
                tokio::time::sleep(std::time::Duration::from_millis(700)).await;
            }
            own::recorder::finish(&p.id);
        }
        "stop" => stop(&load(&args)?)?,
        "diag" => {
            let p = load(&args)?;
            let path = own::diag::bundle(&p.id)?;
            println!("{}", path.display());
        }
        "fp" => {
            let p = load(&args)?;
            let port: u16 = std::fs::read_to_string(profile::dir_for(&p.id).join("port"))?.trim().parse()?;
            println!("{}", serde_json::to_string_pretty(&session::probe(&p, port).await?)?);
        }
        "pool" => match args.get(1).map(|s| s.as_str()).unwrap_or("list") {
            "add" => {
                let text = args.get(2).cloned().unwrap_or_else(|| usage());
                println!("{} added", own::proxy_pool::add(&text)?);
            }
            "check" => {
                let list = own::proxy_pool::load();
                for e in list {
                    let r = own::proxy_pool::check(&e).await;
                    println!("{}\t{}\t{}ms\t{}", if r.ok { "ok" } else { "fail" }, r.url, r.latency_ms, r.country);
                }
                let mut refreshed = own::proxy_pool::load();
                for slot in refreshed.iter_mut() {
                    if let Some(found) = own::proxy_pool::load().iter().find(|x| x.url == slot.url) {
                        *slot = found.clone();
                    }
                }
            }
            "rm" => {
                own::proxy_pool::remove(&args.get(2).cloned().unwrap_or_else(|| usage()))?;
                println!("removed");
            }
            _ => {
                for e in own::proxy_pool::load() {
                    println!("{}\t{}\t{}\t{}ms", if e.ok { "ok" } else { "-" }, e.label, e.url, e.latency_ms);
                }
            }
        },
        "dup" => {
            let p = load(&args)?;
            let c = profile::duplicate(&p.id)?;
            println!("{}", c.id);
        }
        "export" => {
            let p = load(&args)?;
            let path = profile::dir_for(&p.id).join("export.json");
            std::fs::write(&path, profile::export_json(&p.id)?)?;
            println!("{}", path.display());
        }
        "import" => {
            let path = args.get(1).cloned().unwrap_or_else(|| usage());
            let p = profile::import_json(&std::fs::read_to_string(path)?)?;
            println!("{}", p.id);
        }
        "share" => {
            let p = load(&args)?;
            println!("{}", profile::share_link(&p.id)?);
        }
        "addlink" => {
            let link = args.get(1).cloned().unwrap_or_else(|| usage());
            let p = profile::from_share_link(&link)?;
            println!("{}", p.id);
        }
        "workspace" => {
            let (mut name, mut members) = profile::workspace();
            match args.get(1).map(|s| s.as_str()).unwrap_or("show") {
                "name" => name = args.get(2).cloned().unwrap_or(name),
                "member" => {
                    if let Some(m) = args.get(2) {
                        members.push(m.clone());
                    }
                }
                "leave" => {
                    if let Some(m) = args.get(2) {
                        members.retain(|x| x != m);
                    }
                }
                _ => {}
            }
            profile::save_workspace(&name, &members)?;
            println!("{name}\t{} members", members.len());
        }
        "settings" => {
            let mut s = own::settings::load();
            match args.get(1).map(|x| x.as_str()).unwrap_or("show") {
                "lang" => s.language = args.get(2).cloned().unwrap_or(s.language),
                "pin" => s.pin_hash = own::settings::hash_str(&args.get(2).cloned().unwrap_or_default()),
                "nopin" => s.pin_hash.clear(),
                "max" => s.max_profiles = args.get(2).and_then(|v| v.parse().ok()).unwrap_or(0),
                "user" => s.current_user = args.get(2).cloned().unwrap_or(s.current_user),
                "update-url" => s.update_url = args.get(2).cloned().unwrap_or(s.update_url),
                "token" => s.api_token = own::settings::random_token(),
                _ => {}
            }
            own::settings::save(&s)?;
            println!("lang={} max={} user={} token={}", s.language, s.max_profiles, s.current_user, s.api_token);
        }
        "activity" => {
            let n = args.get(1).and_then(|v| v.parse().ok()).unwrap_or(20);
            for e in own::activity::tail(n) {
                println!("{}\t{}\t{}\t{}", e.at, e.kind, e.profile, e.detail);
            }
        }
        "sites" => match args.get(1).map(|x| x.as_str()).unwrap_or("list") {
            "set" => {
                let host = args.get(2).cloned().unwrap_or_else(|| usage());
                let rule = own::sites::SiteRule {
                    canvas: args.get(3).cloned().unwrap_or_default(),
                    webrtc: args.get(4).cloned().unwrap_or_default(),
                    client_rects: String::new(),
                    fonts_real: args.get(5).map(|v| v == "real-fonts").unwrap_or(false),
                };
                own::sites::set(&host, rule)?;
                println!("set {host}");
            }
            "rm" => {
                own::sites::remove(&args.get(2).cloned().unwrap_or_else(|| usage()))?;
                println!("removed");
            }
            _ => {
                for (h, r) in own::sites::load().0 {
                    println!("{h}\tcanvas={}\twebrtc={}\tfonts_real={}", r.canvas, r.webrtc, r.fonts_real);
                }
            }
        },
        "catalog" => match args.get(1).map(|x| x.as_str()).unwrap_or("list") {
            "bulk" => {
            let action = args.get(1).cloned().unwrap_or_else(|| usage());
            let filter = args.get(2).cloned().unwrap_or_default();
            for (id, res) in own::bulk::bulk(&action, &filter)? {
                println!("{id}\t{res}");
            }
        }
        "csv" => {
            let mode = args.get(1).cloned().unwrap_or_else(|| usage());
            let path = args.get(2).cloned().unwrap_or_else(|| usage());
            match mode.as_str() {
                "export" => println!("{} rows -> {}", own::bulk::export(&path)?, path),
                "import" => println!("{} profiles <- {}", own::bulk::import(&path)?, path),
                _ => usage(),
            }
        }
        "selftest" => {
            let p = load(&args)?;
            let port: u16 = std::fs::read_to_string(profile::dir_for(&p.id).join("port"))?.trim().parse()?;
            let v = own::selftest::selftest(port).await?;
            println!("{}", serde_json::to_string_pretty(&v)?);
        }
        "fetch" => {
                let name = args.get(2).cloned().unwrap_or_else(|| usage());
                own::catalog::fetch(&name).await?;
                println!("installed {name}");
            }
            "rm" => {
                own::catalog::remove(&args.get(2).cloned().unwrap_or_else(|| usage()))?;
                println!("removed");
            }
            _ => {
                for i in own::catalog::load() {
                    println!("{}\t{}\t{}", if own::catalog::installed(&i.name) { "installed" } else { "-" }, i.name, i.description);
                }
            }
        },
        "robot" => match args.get(1).map(|x| x.as_str()).unwrap_or("show") {
            "run" => {
                let job = own::robot::load().ok_or_else(|| anyhow::anyhow!("no robot job saved"))?;
                for (id, n, err) in own::robot::run(&job).await? {
                    println!("{id}\t{n}\t{err}");
                }
            }
            _ => {
                let source = args.get(1).cloned().unwrap_or_else(|| usage());
                let mut targets: Vec<String> = Vec::new();
                for t in args.iter().skip(2) {
                    let id = profile::load(t).map(|p| p.id).unwrap_or_else(|_| t.clone());
                    targets.push(id);
                }
                let job = own::robot::Job { source, targets };
                own::robot::save(&job)?;
                println!("saved {} targets", job.targets.len());
            }
        },
        "sync" => match args.get(1).map(|x| x.as_str()).unwrap_or("export") {
            "export" => {
                let dir = std::path::PathBuf::from(args.get(2).cloned().unwrap_or_else(|| usage()));
                println!("{} items", own::sync::export_all(&dir)?);
            }
            "import" => {
                let dir = std::path::PathBuf::from(args.get(2).cloned().unwrap_or_else(|| usage()));
                println!("{} items", own::sync::import_all(&dir)?);
            }
            _ => usage(),
        },
        "user" => match args.get(1).map(|x| x.as_str()).unwrap_or("list") {
            "add" => {
                let name = args.get(2).cloned().unwrap_or_else(|| usage());
                let role = args.get(3).cloned().unwrap_or_else(|| "user".into());
                let u = own::users::add(&name, &role)?;
                println!("{}\t{}\t{}", u.name, u.role, u.token);
            }
            "rm" => {
                own::users::remove(&args.get(2).cloned().unwrap_or_else(|| usage()))?;
                println!("removed");
            }
            "role" => {
                own::users::set_role(&args.get(2).cloned().unwrap_or_else(|| usage()), &args.get(3).cloned().unwrap_or_else(|| "user".into()))?;
                println!("updated");
            }
            _ => {
                for u in own::users::load() {
                    println!("{}\t{}\t{}", u.name, u.role, u.token);
                }
            }
        },
        "bulk" => {
            let action = args.get(1).cloned().unwrap_or_else(|| usage());
            let filter = args.get(2).cloned().unwrap_or_default();
            for (id, res) in own::bulk::bulk(&action, &filter)? {
                println!("{id}\t{res}");
            }
        }
        "csv" => {
            let mode = args.get(1).cloned().unwrap_or_else(|| usage());
            let path = args.get(2).cloned().unwrap_or_else(|| usage());
            match mode.as_str() {
                "export" => println!("{} rows -> {}", own::bulk::export(&path)?, path),
                "import" => println!("{} profiles <- {}", own::bulk::import(&path)?, path),
                _ => usage(),
            }
        }
        "selftest" => {
            let p = load(&args)?;
            let port: u16 = std::fs::read_to_string(profile::dir_for(&p.id).join("port"))?.trim().parse()?;
            let v = own::selftest::selftest(port).await?;
            println!("{}", serde_json::to_string_pretty(&v)?);
        }
        "fetch" => {
            let cc = args.get(1).filter(|a| a.len() == 2 && a.chars().all(|c| c.is_ascii_alphabetic())).cloned();
            let limit: usize = args.get(2).and_then(|v| v.parse().ok()).unwrap_or(20);
            let kept = own::proxysource::refresh(cc.as_deref(), limit).await?;
            println!("kept {} proxies", kept.len());
            for e in kept.iter().take(10) {
                println!("{}\t{}ms\t{}", e.country, e.latency_ms, e.url);
            }
        }
        "assign" => {
            let p = load(&args)?;
            let cc = args.get(2).cloned().unwrap_or_else(|| {
                own::proxysource::country_for_locale(&p.fingerprint.locale).unwrap_or("DE").to_string()
            });
            match own::proxysource::best_for(&cc) {
                Some(best) => {
                    let mut prof = p.clone();
                    prof.proxy = best.url.clone();
                    profile::save(&prof)?;
                    println!("{} -> {} ({}ms)", prof.id, best.url, best.latency_ms);
                }
                None => println!("no healthy proxy for {cc}; run: own fetch {cc}"),
            }
        }
        "budget" => {
            let url = args.get(1).cloned().unwrap_or_else(|| usage());
            let secs = args.get(2).and_then(|v| v.parse().ok()).unwrap_or(0);
            own::proxy_pool::set_budget(&url, secs)?;
            println!("budget {secs}s");
        }
        "mobile" => {
            let p = load(&args)?;
            let on = args.get(2).map(|v| v != "off").unwrap_or(true);
            let mut prof = p.clone();
            prof.android = on;
            if let Some(dev) = args.get(3) {
                prof.device = dev.clone();
            }
            profile::save(&prof)?;
            println!("{} android={} device={}", prof.id, prof.android, prof.device);
        }
        "push" => {
            let url = args.get(1).cloned().unwrap_or_else(|| usage());
            let token = own::settings::load().api_token;
            let bundle = own::sync::bundle()?;
            let client = reqwest::Client::new();
            let r = client
                .post(format!("{url}/api/sync/push"))
                .bearer_auth(token)
                .json(&bundle)
                .send()
                .await?;
            println!("{} {}", r.status(), r.text().await.unwrap_or_default());
        }
        "pull" => {
            let url = args.get(1).cloned().unwrap_or_else(|| usage());
            let token = own::settings::load().api_token;
            let client = reqwest::Client::new();
            let v: serde_json::Value = client
                .get(format!("{url}/api/sync/pull"))
                .bearer_auth(token)
                .send()
                .await?
                .json()
                .await?;
            println!("merged {} items", own::sync::apply_bundle(&v)?);
        }
        "android" => match args.get(1).map(|x| x.as_str()).unwrap_or("list") {
            "list" => {
                let list = own::android::devices();
                if list.is_empty() {
                    println!("no adb devices (install platform-tools and enable USB debugging)");
                }
                for d in list {
                    println!("{}\t{}\t{}", d.serial, d.model, d.state);
                }
            }
            "use" => {
                let p = load(&args)?;
                let serial = args.get(3).cloned().unwrap_or_else(|| usage());
                let mut prof = p.clone();
                prof.android = true;
                prof.android_serial = serial.clone();
                profile::save(&prof)?;
                println!("{} -> device {}", prof.id, serial);
            }
            "off" => {
                let p = load(&args)?;
                let mut prof = p.clone();
                prof.android_serial.clear();
                profile::save(&prof)?;
                println!("{} -> local emulation", prof.id);
            }
            _ => usage(),
        },
        "plan" => match args.get(1).map(|x| x.as_str()).unwrap_or("list") {
            "set" => {
                let user = args.get(2).cloned().unwrap_or_else(|| usage());
                let name = args.get(3).cloned().unwrap_or_else(|| usage());
                own::users::set_plan(&user, &name)?;
                println!("{user} -> {name}");
            }
            "define" => {
                let name = args.get(2).cloned().unwrap_or_else(|| usage());
                let max: u32 = args.get(3).and_then(|v| v.parse().ok()).unwrap_or(0);
                let traffic: u64 = args.get(4).and_then(|v| v.parse().ok()).unwrap_or(0);
                let mut list = own::users::plans();
                list.retain(|p| p.name != name);
                list.push(own::users::Plan { name: name.clone(), max_profiles: max, traffic_seconds: traffic });
                own::users::save_plans(&list)?;
                println!("plan {name}: {max} profiles, {traffic}s traffic");
            }
            _ => {
                let plans = own::users::plans();
                for u in own::users::load() {
                    let p = plans.iter().find(|p| p.name == u.plan).map(|p| format!("{} ({} profiles, {}s)", p.name, p.max_profiles, p.traffic_seconds)).unwrap_or_else(|| "default".into());
                    println!("{}\t{}\t{}", u.name, u.role, p);
                }
            }
        },
        "owner" => {
            let p = load(&args)?;
            let who = args.get(2).cloned().unwrap_or_else(|| usage());
            let mut prof = p.clone();
            prof.owner = who.clone();
            profile::save(&prof)?;
            println!("{} owned by {}", prof.id, who);
        }
        "engine" => {
            // `own engine check` / `own engine pin <version>` act on the engine
            // itself; anything else switches the engine of a profile.
            let sub = args.get(1).map(|s| s.as_str()).unwrap_or("");
            if sub == "check" || sub == "pin" {
                if sub == "check" {
                    let used = own::engine_orbita::exe().ok();
                    let current = used.as_ref().and_then(|e| own::engine_orbita::version_of(e));
                    println!(
                        "current: {}",
                        current.map(|v| v.to_string()).unwrap_or_else(|| "none".into())
                    );
                    for b in own::engine_orbita::builds() {
                        let mark = if used.as_ref().map(|e| e.starts_with(&b.path)).unwrap_or(false) { "*" } else { " " };
                        println!("{mark} {} {} ({})", b.version, b.path.display(), b.origin);
                    }
                    match own::engine_orbita::update_available() {
                        Some(b) => println!("update available: {} at {}", b.version, b.path.display()),
                        None => println!("up to date"),
                    }
                } else {
                    let want: u32 = args
                        .get(2)
                        .and_then(|v| v.parse().ok())
                        .unwrap_or_else(|| usage());
                    let build = own::engine_orbita::builds()
                        .into_iter()
                        .find(|b| b.version == want)
                        .ok_or_else(|| anyhow::anyhow!("no build {want}"))?;
                    let dest = own::engine_orbita::pin(&build)?;
                    println!("pinned {} -> {}", want, dest.display());
                }
                return Ok(());
            }
            let p = load(&args)?;
            let kind = args.get(2).cloned().unwrap_or_else(|| usage());
            let mut prof = p.clone();
            prof.engine = kind.clone();
            if kind == "gologin" {
                prof.engine_profile = args.get(3).cloned().unwrap_or_default();
            }
            if kind == "orbita" {
                prof.engine_pin = args.get(3).cloned().unwrap_or_default();
            }
            profile::save(&prof)?;
            println!("{} engine={} target={}", prof.id, prof.engine, prof.engine_profile);
        }
        "syncdir" => {
            let sub = args.get(1).cloned().unwrap_or_else(|| "now".into());
            let mut s = own::settings::load();
            match sub.as_str() {
                "set" => {
                    s.sync_dir = args.get(2).cloned().unwrap_or_default();
                    if let Some(m) = args.get(3).and_then(|v| v.parse::<u64>().ok()) {
                        s.sync_minutes = m.max(1);
                    }
                    own::settings::save(&s)?;
                    println!("sync dir {} every {} min", s.sync_dir, s.sync_minutes);
                }
                "off" => {
                    s.sync_dir = String::new();
                    own::settings::save(&s)?;
                    println!("sync off");
                }
                _ => {
                    let (sent, got) = own::sync_dir::run_once()?;
                    println!("pushed {sent}, pulled {got}");
                }
            }
        }
        "vault" => {
            let id = args.get(1).cloned().unwrap_or_else(|| usage());
            let p = own::profile::load(&id)?;
            match args.get(2).map(|s| s.as_str()).unwrap_or("show") {
                "set" => {
                    own::vault::write(&p.id, &args.get(3).cloned().unwrap_or_default())?;
                    println!("vault written ({})", own::profile::dir_for(&p.id).join("vault.bin").display());
                }
                "add" => {
                    let mut text = own::vault::read(&p.id);
                    if !text.is_empty() && !text.ends_with('\n') {
                        text.push('\n');
                    }
                    text.push_str(&args.get(3).cloned().unwrap_or_default());
                    own::vault::write(&p.id, &text)?;
                    println!("appended");
                }
                _ => print!("{}", own::vault::read(&p.id)),
            }
        }
        "tmpl" => {
            let sub = args.get(1).cloned().unwrap_or_else(|| "list".into());
            match sub.as_str() {
                "list" => {
                    for t in own::template::list() {
                        println!("{t}");
                    }
                }
                "save" => {
                    let p = own::profile::load(&args.get(2).cloned().unwrap_or_else(|| usage()))?;
                    let name = args.get(3).cloned().unwrap_or_else(|| usage());
                    let file = own::template::save(&p, &name)?;
                    println!("saved {} -> {}", name, file.display());
                }
                "new" => {
                    let name = args.get(2).cloned().unwrap_or_else(|| usage());
                    let count: usize = args.get(3).and_then(|v| v.parse().ok()).unwrap_or(1);
                    let t = own::template::load(&name)?;
                    let locale = flag(&args, "--locale");
                    for id in own::template::instantiate(&t, &name, count, locale.as_deref())? {
                        println!("{id}");
                    }
                }
                "apply" => {
                    let name = args.get(2).cloned().unwrap_or_else(|| usage());
                    let p = own::profile::load(&args.get(3).cloned().unwrap_or_else(|| usage()))?;
                    let mut prof = p.clone();
                    let mut fp = own::template::load(&name)?.fingerprint;
                    fp.locale = p.fingerprint.locale.clone();
                    prof.fingerprint = fp;
                    own::profile::save(&prof)?;
                    println!("applied {name} to {}", prof.id);
                }
                _ => usage(),
            }
        }
        "update" => {
            match own::update::latest().await {
                Ok(l) => {
                    let cur = env!("CARGO_PKG_VERSION");
                    if own::update::newer(&l.tag, cur) {
                        println!("update available: {cur} -> {} ({})", l.tag, l.url);
                    } else {
                        println!("up to date ({cur}, latest {})", l.tag);
                    }
                }
                Err(e) => println!("update check failed: {e}"),
            }
        }
        "lang" => {
            let sub = args.get(1).cloned().unwrap_or_else(|| "list".into());
            match sub.as_str() {
                "set" => {
                    let code = args.get(2).cloned().unwrap_or_else(|| "en".into());
                    let mut s = own::settings::load();
                    s.language = code.clone();
                    own::settings::save(&s)?;
                    println!("language={code}");
                }
                _ => {
                    for l in own::i18n::languages() {
                        println!("{l}\t{}\t{}", own::i18n::tr(&l, "profiles"), own::i18n::tr(&l, "settings"));
                    }
                }
            }
        }
        "ext" => {
            let sub = args.get(1).cloned().unwrap_or_else(|| "list".into());
            match sub.as_str() {
                "install" => {
                    let id = args.get(2).cloned().unwrap_or_else(|| usage());
                    let (dir, name, version) = own::catalog::install_by_id(&id).await?;
                    println!("installed {name} {version} as {dir}");
                    if let Some(pid) = args.get(3) {
                        let mut p = own::profile::load(pid)?;
                        if !p.extensions.contains(&dir) {
                            p.extensions.push(dir.clone());
                        }
                        own::profile::save(&p)?;
                        println!("{} extensions: {}", p.id, p.extensions.join(","));
                    }
                }
                _ => {
                    for n in own::profile::library_list() {
                        println!("{n}");
                    }
                }
            }
        }
        "proxy" => {
            let sub = args.get(1).cloned().unwrap_or_else(|| usage());
            if sub == "health" {
                tokio::time::timeout(std::time::Duration::from_secs(240), own::proxy_rotate::health_pass())
                    .await
                    .ok();
                println!("health pass done");
                return Ok(());
            }
            let id = args.get(2).cloned().unwrap_or_else(|| usage());
            let mut p = own::profile::load(&id)?;
            match sub.as_str() {
                "mode" => {
                    p.proxy_mode = args.get(3).cloned().unwrap_or_else(|| "off".into());
                    if let Some(t) = args.get(4).and_then(|v| v.parse::<u64>().ok()) {
                        p.proxy_ttl = t;
                    }
                    own::profile::save(&p)?;
                    println!("{} proxy_mode={} ttl={}", p.id, p.proxy_mode, p.proxy_ttl);
                }
                "budget" => {
                    p.proxy_daily_seconds = args.get(3).and_then(|v| v.parse().ok()).unwrap_or(0);
                    own::profile::save(&p)?;
                    println!("{} daily budget {}s", p.id, p.proxy_daily_seconds);
                }
                "rotate" => {
                    let url = own::proxy_rotate::rotate(&mut p)?;
                    println!("{} -> {}", p.id, url);
                }
                _ => usage(),
            }
        }
        "pushfp" => {
            let p = load(&args)?;
            own::engine_gologin::push(&p).await?;
            println!("pushed fingerprint to {}", p.engine_profile);
        }
        "repair" => {
            let p = load(&args)?;
            stop(&p).ok();
            profile::repair(&p.id)?;
            println!("repaired {}", p.id);
        }
        "cookies" => {
            let p = load(&args)?;
            let port: u16 = std::fs::read_to_string(profile::dir_for(&p.id).join("port"))?.trim().parse()?;
            match args.get(2).map(|s| s.as_str()).unwrap_or("export") {
                "export" => {
                    let v = session::cookies_export(port).await?;
                    let n = v.as_array().map(|a| a.len()).unwrap_or(0);
                    let path = profile::dir_for(&p.id).join("cookies.json");
                    std::fs::write(&path, serde_json::to_vec_pretty(&v)?)?;
                    println!("{n} cookies -> {}", path.display());
                }
                "import" => {
                    let txt = std::fs::read_to_string(profile::dir_for(&p.id).join("cookies.json"))?;
                    let v: serde_json::Value = serde_json::from_str(&txt)?;
                    println!("{} cookies", session::cookies_import(port, &v).await?);
                }
                "clear" => {
                    session::cookies_clear(port).await?;
                    println!("cleared");
                }
                other => println!("unknown cookie op {other}"),
            }
        }
        "rm" => {
            let p = load(&args)?;
            stop(&p).ok();
            std::fs::remove_dir_all(profile::dir_for(&p.id))?;
        }
        _ => usage(),
    }
    Ok(())
}

fn load(args: &[String]) -> Result<Profile> {
    profile::load(args.get(1).cloned().unwrap_or_else(|| usage()).as_str())
}

fn stop(p: &Profile) -> Result<()> {
    let pid = std::fs::read_to_string(profile::dir_for(&p.id).join("pid"))?;
    own::sys::kill_pid(pid.trim());
    std::thread::sleep(std::time::Duration::from_millis(1200));
    profile::after_stop(p);
    if let Ok(launched) = std::fs::read_to_string(profile::dir_for(&p.id).join("launched_at")) {
        if let Ok(secs) = launched.trim().parse::<u64>() {
            let now = profile::now().parse::<u64>().unwrap_or(0);
            let ran = now.saturating_sub(secs);
            if !p.proxy.is_empty() {
                own::proxy_pool::add_usage(&p.proxy, ran);
            }
            own::activity::log("stop", &p.id, &format!("ran {ran}s"));
        }
    }
    println!("stopped {}", p.id);
    Ok(())
}










