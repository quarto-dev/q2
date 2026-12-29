/*
 * lua/brand.rs
 * Copyright (c) 2026 Posit, PBC
 *
 * `quarto.brand` (GH #1737): the document's brand colors, fonts and logos,
 * with Quarto 1's five functions. The host resolves the brand and converts
 * its values for the output format; these only look them up.
 */

use std::sync::Arc;

use mlua::{Lua, Result, Table, Value};

use super::json::json_to_lua;
use crate::lua_options::{HostBrand, HostBrandMode};

/// Register `quarto.brand`. Always present: without a brand `has_mode` is
/// false and the getters return nil, as in Quarto 1.
pub(super) fn register_quarto_brand(lua: &Lua, brand: Option<&Arc<HostBrand>>) -> Result<()> {
    let quarto: Table = lua.globals().get("quarto")?;
    let table = lua.create_table()?;
    let brand = brand.cloned().unwrap_or_default();

    let b = brand.clone();
    table.set(
        "has_mode",
        lua.create_function(move |_, mode: Option<String>| {
            Ok(mode_data(&b, "has_mode", mode.as_deref())?.is_some())
        })?,
    )?;

    let b = brand.clone();
    table.set(
        "get_color_css",
        lua.create_function(move |_, (mode, name): (Option<String>, Option<String>)| {
            let data = mode_data(&b, "get_color_css", mode.as_deref())?;
            Ok(data
                .zip(name)
                .and_then(|(d, n)| d.color_css.get(&n).cloned()))
        })?,
    )?;

    let b = brand.clone();
    table.set(
        "get_color",
        lua.create_function(move |lua, (mode, name): (Option<String>, Option<String>)| {
            let data = mode_data(&b, "get_color", mode.as_deref())?;
            match data.zip(name).and_then(|(d, n)| d.color.get(&n)) {
                Some(Ok(color)) => Ok(Some(color.clone())),
                Some(Err(problem)) => {
                    warn(lua, "get_color", problem)?;
                    Ok(None)
                }
                None => Ok(None),
            }
        })?,
    )?;

    let b = brand.clone();
    table.set(
        "get_typography",
        lua.create_function(move |lua, (mode, name): (Option<String>, Option<String>)| {
            let data = mode_data(&b, "get_typography", mode.as_deref())?;
            let Some(slot) = data.zip(name).and_then(|(d, n)| d.typography.get(&n)) else {
                return Ok(Value::Nil);
            };
            for problem in &slot.problems {
                warn(lua, "get_typography", problem)?;
            }
            json_to_lua(lua, &slot.options)
        })?,
    )?;

    table.set(
        "get_logo",
        lua.create_function(move |lua, (mode, name): (Option<String>, Option<String>)| {
            let data = mode_data(&brand, "get_logo", mode.as_deref())?;
            match data.zip(name).and_then(|(d, n)| d.logo.get(&n)) {
                Some(logo) => json_to_lua(lua, logo),
                None => Ok(Value::Nil),
            }
        })?,
    )?;

    quarto.set("brand", table)
}

/// The data of `mode`, `None` when the brand does not define it. Anything
/// but `"light"` or `"dark"` is an error (Quarto 1 asserts).
fn mode_data<'a>(
    brand: &'a HostBrand,
    function: &str,
    mode: Option<&str>,
) -> Result<Option<&'a HostBrandMode>> {
    match mode {
        Some("light") => Ok(brand.light.as_ref()),
        Some("dark") => Ok(brand.dark.as_ref()),
        other => Err(mlua::Error::runtime(format!(
            "quarto.brand.{function}: the mode must be \"light\" or \"dark\", got {}",
            other.map_or_else(|| "nil".to_string(), |m| format!("\"{m}\""))
        ))),
    }
}

fn warn(lua: &Lua, function: &str, problem: &str) -> Result<()> {
    let message = format!("quarto.brand.{function}: {problem}");
    if !super::diagnostics::push_caller_diagnostic(lua, "warning", message.clone())? {
        eprintln!("(W) {message}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lua_options::HostBrandTypography;
    use serde_json::json;

    /// A `quarto` table with a diagnostics channel, and `quarto.brand`.
    fn lua_with(brand: Option<HostBrand>) -> Lua {
        let lua = Lua::new();
        lua.load("quarto = { _diagnostics = {} }").exec().unwrap();
        register_quarto_brand(&lua, brand.map(Arc::new).as_ref()).unwrap();
        lua
    }

    fn brand() -> HostBrand {
        let map = |pairs: &[(&str, &str)]| {
            pairs
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect()
        };
        HostBrand {
            light: Some(HostBrandMode {
                color_css: map(&[("primary", "#b22222"), ("odd", "nonsense")]),
                color: [
                    ("primary".to_string(), Ok("rgb(\"#b22222\")".to_string())),
                    ("odd".to_string(), Err("`nonsense` is odd".to_string())),
                ]
                .into(),
                typography: [(
                    "base".to_string(),
                    HostBrandTypography {
                        options: json!({"family": "Open Sans", "line-height": 1.5}),
                        problems: vec!["`base.size`: bad".to_string()],
                    },
                )]
                .into(),
                logo: [(
                    "small".to_string(),
                    json!({"path": "logo.png", "alt": "Logo"}),
                )]
                .into(),
            }),
            dark: None,
        }
    }

    fn eval<T: mlua::FromLua>(lua: &Lua, src: &str) -> T {
        lua.load(src).eval().unwrap()
    }

    #[test]
    fn looks_values_up_by_mode_and_name() {
        let lua = lua_with(Some(brand()));
        for check in [
            "quarto.brand.has_mode('light') == true",
            "quarto.brand.has_mode('dark') == false",
            "quarto.brand.get_color_css('light', 'primary') == '#b22222'",
            "quarto.brand.get_color('light', 'primary') == 'rgb(\"#b22222\")'",
            "quarto.brand.get_typography('light', 'base').family == 'Open Sans'",
            "quarto.brand.get_typography('light', 'base')['line-height'] == 1.5",
            "quarto.brand.get_logo('light', 'small').path == 'logo.png'",
            "quarto.brand.get_logo('light', 'small').alt == 'Logo'",
            // Unknown names, no name, and a mode without a brand.
            "quarto.brand.get_color_css('light', 'nope') == nil",
            "quarto.brand.get_color('light') == nil",
            "quarto.brand.get_typography('light', 'nope') == nil",
            "quarto.brand.get_logo('light', 'nope') == nil",
            "quarto.brand.get_color('dark', 'primary') == nil",
            "quarto.brand.get_logo('dark', 'small') == nil",
        ] {
            assert!(eval::<bool>(&lua, &format!("return {check}")), "{check}");
        }
    }

    #[test]
    fn without_a_brand_every_function_still_exists() {
        let lua = lua_with(None);
        for check in [
            "quarto.brand.has_mode('light') == false",
            "quarto.brand.get_color_css('light', 'primary') == nil",
            "quarto.brand.get_color('light', 'primary') == nil",
            "quarto.brand.get_typography('dark', 'base') == nil",
            "quarto.brand.get_logo('dark', 'small') == nil",
        ] {
            assert!(eval::<bool>(&lua, &format!("return {check}")), "{check}");
        }
    }

    #[test]
    fn another_mode_is_an_error() {
        let lua = lua_with(None);
        for (call, got) in [
            ("has_mode('both')", "got \"both\""),
            ("get_color('Light', 'primary')", "got \"Light\""),
            ("get_logo()", "got nil"),
        ] {
            let err = lua
                .load(format!("return quarto.brand.{call}"))
                .eval::<Value>()
                .unwrap_err()
                .to_string();
            assert!(err.contains(got), "{call}: {err}");
        }
    }

    /// A value the format cannot express warns when it is asked for, and
    /// only then.
    #[test]
    fn an_unconvertible_value_warns_at_the_call() {
        let lua = lua_with(Some(brand()));
        lua.load("quarto.brand.get_color('light', 'primary')")
            .exec()
            .unwrap();
        assert_eq!(eval::<i64>(&lua, "return #quarto._diagnostics"), 0);
        lua.load(
            "\nassert(quarto.brand.get_color('light', 'odd') == nil)\n\
             assert(quarto.brand.get_typography('light', 'base').size == nil)",
        )
        .set_name("@filter.lua")
        .exec()
        .unwrap();
        assert_eq!(eval::<i64>(&lua, "return #quarto._diagnostics"), 2);
        let entry: Table = eval(&lua, "return quarto._diagnostics[1]");
        assert_eq!(entry.get::<String>("kind").unwrap(), "warning");
        let message: String = entry.get("message").unwrap();
        assert!(message.contains("`nonsense` is odd"), "{message}");
    }

    /// A script that edits a returned table does not change the brand.
    #[test]
    fn returned_tables_are_copies() {
        let lua = lua_with(Some(brand()));
        lua.load("quarto.brand.get_logo('light', 'small').path = 'x'")
            .exec()
            .unwrap();
        assert_eq!(
            eval::<String>(&lua, "return quarto.brand.get_logo('light', 'small').path"),
            "logo.png"
        );
    }
}
