//! What a catalog's `[kotlin]` names, looked up.

use camino::{Utf8Path, Utf8PathBuf};
use gallery_build::{Kotlin, Runtime};

/// `kotlin` of the config in `dir`, with its paths made absolute.
///
/// # Errors
/// When its module is no Gradle path.
pub(super) fn resolved(mut kotlin: Kotlin, dir: &Utf8Path) -> Result<Kotlin, String> {
    if !kotlin.module.starts_with(':') {
        return Err(format!(
            "[kotlin] module is `{}`; it is a Gradle path, such as `:catalog`",
            kotlin.module
        ));
    }
    let project = dir.join(&kotlin.project);
    // One spelling however it is reached,
    // as what is built of it is kept by its path.
    kotlin.project = project.canonicalize_utf8().unwrap_or(project);
    for runtime in [&mut kotlin.jdk, &mut kotlin.gradle] {
        if let Runtime::Path(path) = runtime {
            // Its links left as they are: mise's shims all lead
            // to mise, which goes by the name it is started with.
            *path = dir.join(&*path);
        }
    }
    for option in &mut kotlin.jvm_args {
        *option = option.replace("{config_dir}", dir.as_str());
    }
    Ok(kotlin)
}

/// The path of `runtime`, or an error that names `setting`.
///
/// # Errors
/// When the variable is unset or holds
/// no absolute path, or nothing is there.
pub(super) fn find(runtime: &Runtime, setting: &str) -> Result<Utf8PathBuf, String> {
    find_among(runtime, setting, |variable| std::env::var(variable).ok())
}

fn find_among(
    runtime: &Runtime,
    setting: &str,
    variable: impl Fn(&str) -> Option<String>,
) -> Result<Utf8PathBuf, String> {
    let (path, source) = match runtime {
        Runtime::Path(path) => (path.clone(), format!("{setting}.path")),
        Runtime::Env(name) => {
            let value = variable(name).filter(|value| !value.is_empty());
            let value = value.ok_or_else(|| {
                format!("{setting}.env names `{name}`, which is not set in this environment")
            })?;
            (value.into(), format!("{setting}.env's `{name}`"))
        }
    };
    if !path.is_absolute() {
        return Err(format!("{source} is `{path}`, which is not a full path"));
    }
    if !path.exists() {
        return Err(format!("{source} is `{path}`, and nothing is there"));
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::temp_dir;

    fn kotlin(module: &str) -> Kotlin {
        Kotlin {
            project: "ui".into(),
            module: module.to_owned(),
            jdk: Runtime::Env("JAVA_HOME".to_owned()),
            gradle: Runtime::Path("ui/gradlew".into()),
            jvm_args: Vec::new(),
            hang: 0,
        }
    }

    #[test]
    fn its_paths_are_taken_from_beside_the_config() {
        let dir = temp_dir();
        let resolved = resolved(kotlin(":catalog"), &dir).expect("a Gradle path");
        assert_eq!(resolved.project, dir.join("ui"));
        assert_eq!(resolved.jdk, Runtime::Env("JAVA_HOME".to_owned()));
        assert_eq!(resolved.gradle, Runtime::Path(dir.join("ui/gradlew")));
    }

    #[test]
    fn a_jvm_argument_can_name_what_is_beside_the_config() {
        let dir = temp_dir();
        let mut kotlin = kotlin(":catalog");
        kotlin.jvm_args = vec![
            "-Djna.library.path={config_dir}/native:{config_dir}/more".to_owned(),
            "-Xmx1g".to_owned(),
        ];
        let resolved = resolved(kotlin, &dir).expect("a Gradle path");
        let path = format!("-Djna.library.path={dir}/native:{dir}/more");
        assert_eq!(resolved.jvm_args, [path, "-Xmx1g".to_owned()]);
    }

    #[test]
    fn a_module_is_a_gradle_path() {
        let error = resolved(kotlin("catalog"), &temp_dir()).expect_err("not a Gradle path");
        assert!(error.contains("module is `catalog`"), "{error}");
    }

    #[test]
    fn a_runtime_is_where_its_setting_says_or_the_setting_is_named_in_the_refusal() {
        let there = temp_dir();
        let gone = there.join("gone");
        let variable = |name: &str| match name {
            "SET" => Some(there.to_string()),
            "EMPTY" => Some(String::new()),
            "BARE" => Some("java".to_owned()),
            "GONE" => Some(gone.to_string()),
            _ => None,
        };
        let find = |runtime: Runtime| find_among(&runtime, "[kotlin] jdk", variable);
        let env = |name: &str| Runtime::Env(name.to_owned());

        assert_eq!(find(env("SET")), Ok(there.clone()));
        assert_eq!(find(Runtime::Path(there.clone())), Ok(there.clone()));
        for (runtime, says) in [
            (
                env("UNSET"),
                "[kotlin] jdk.env names `UNSET`, which is not set",
            ),
            (
                env("EMPTY"),
                "[kotlin] jdk.env names `EMPTY`, which is not set",
            ),
            (
                env("BARE"),
                "[kotlin] jdk.env's `BARE` is `java`, which is not a full path",
            ),
            (env("GONE"), "nothing is there"),
            (Runtime::Path(gone.clone()), "[kotlin] jdk.path is"),
        ] {
            let error = find(runtime).expect_err(says);
            assert!(error.contains(says), "{error}");
        }
    }
}
