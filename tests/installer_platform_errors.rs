#[cfg(unix)]
#[test]
fn installer_explains_unsupported_platforms_on_stderr() {
    let script = format!(
        "{}\n{}",
        r#"uname() {
    case "$1" in
        -s) echo "$TEST_OS" ;;
        -m) echo "$TEST_ARCH" ;;
        *) return 2 ;;
    esac
}
curl() { echo "unexpected network access" >&2; return 99; }
mktemp() { echo "unexpected staging" >&2; return 99; }"#,
        include_str!("../install.sh")
    );
    for (os, arch, expected) in [
        ("FreeBSD", "x86_64", "Unsupported OS: freebsd"),
        ("Linux", "armv7l", "Unsupported architecture: armv7l"),
    ] {
        let out = std::process::Command::new("sh")
            .args(["-c", script.as_str()])
            .env("TEST_OS", os)
            .env("TEST_ARCH", arch)
            .output()
            .expect("run installer");
        assert_eq!(out.status.code(), Some(1));
        assert!(out.stdout.is_empty());
        assert_eq!(String::from_utf8(out.stderr).unwrap().trim_end(), expected);
    }
}
