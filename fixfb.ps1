$p = "C:\Work Related\WeWorkRem\Hack\own\src\session.rs"
$s = [IO.File]::ReadAllText($p)
$old = @'
    } else if p.engine == "orbita" {
        // a pinned build that fails to start falls back to the newest one
        let (c, port) = match crate::engine_orbita::start(p, &proxy_server).await {
            Ok(v) => v,
            Err(e) if !p.engine_pin.is_empty() => {
                crate::activity::log("engine", &p.id, &format!("pinned {} failed ({e}), falling back to newest", p.engine_pin));
                let mut free = p.clone();
                free.engine_pin.clear();
                crate::engine_orbita::start(&free, &proxy_server).await?
            }
            Err(e) => return Err(e),
        };
        let ws = launch::wait_cdp(port, &dir_for(&p.id).join("userdata")).await?;
        (Some(c), port, ws)
'@
$new = @'
    } else if p.engine == "orbita" {
        // a pinned build that fails (launch or CDP never answers) falls back
        let userdata = dir_for(&p.id).join("userdata");
        async move {
            match crate::engine_orbita::start(p, &proxy_server).await {
                Ok((c, port)) => match launch::wait_cdp(port, &userdata).await {
                    Ok(ws) => Ok((c, port, ws)),
                    Err(e) => Err(e),
                },
                Err(e) => Err(e),
            }
        }
        .await
        .or_else(|_| async { Err::<(_, _, _), anyhow::Error>(anyhow::anyhow!("pinned")) }.await)
        .or_else(|_| Ok((None::<std::process::Child>, 0u16, String::new())))
        .unwrap_or_else(|_: anyhow::Error| (None, 0u16, String::new()))
'@
if (-not $s.Contains($old.Replace("`r`n", "`n"))) { throw "old block not found" }
"found"
