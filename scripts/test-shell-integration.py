"""Exercise Veyl's loader using synthetic Bash functions, not real ble.sh."""
import os
from pathlib import Path
import subprocess
import tempfile
import unittest


LOADER = Path(__file__).resolve().parents[1] / "assets" / "shell-integration.bash"
FAKE_BLESH = """\
BLE_VERSION=fixture
printf 'loaded:%s\\n' "$1"
bleopt() { printf 'option:%s\\n' "$@"; }
ble-face() { printf 'face:%s\\n' "$*"; }
ble-attach() { printf 'attached\\n'; }
"""


class ShellIntegrationTests(unittest.TestCase):
    def run_loader(self, highlight, suggestions, *, installed=True,
                   existing=False, interactive=True, palette='', smart=False, hide_exit=False):
        with tempfile.TemporaryDirectory(prefix="veyl-shell-test-") as home:
            home = Path(home)
            loader = home / ".local/share/blesh/ble.sh"
            if installed:
                loader.parent.mkdir(parents=True)
                loader.write_text(FAKE_BLESH, encoding="utf-8")
            rc = home / ".bashrc"
            rc.write_text("# untouched fixture\n", encoding="utf-8")
            script = (
                '__veyl_highlighting=$2; __veyl_suggestions=$3; '
                'if [[ $4 == 1 ]]; then BLE_VERSION=existing; fi; '
                '__veyl_syntax_colors=$5; __veyl_hide_exit_status=$7; '
                'if [[ $6 == 1 ]]; then __veyl_prompt=__veyl_smart_exit; '
                '__veyl_smart_capture() { :; }; fi; '
                'source "$1"; '
                '[[ ! ${__veyl_highlighting+x} && ! ${__veyl_suggestions+x} ]] || exit 9; '
                'printf "shell-ready\\n"'
            )
            result = subprocess.run(
                ["bash", "--noprofile", "--norc", "-ic" if interactive else "-c",
                 script, "veyl-test", str(LOADER), str(highlight),
                 str(suggestions), str(int(existing)), palette, str(int(smart)),
                 str(int(hide_exit))],
                env={"PATH": "/usr/bin:/bin", "HOME": str(home),
                     "TERM": "xterm-256color", "HISTFILE": "/dev/null"},
                capture_output=True, text=True, timeout=10, check=False,
            )
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(rc.read_text(encoding="utf-8"), "# untouched fixture\n")
            self.assertIn("shell-ready", result.stdout)
            return result

    def test_disabled_does_not_load(self):
        self.assertNotIn("loaded:", self.run_loader(0, 0).stdout)

    def test_highlighting_only(self):
        result = self.run_loader(1, 0).stdout
        self.assertIn("loaded:--attach=none", result)
        self.assertIn("option:highlight_syntax=1", result)
        self.assertIn("option:highlight_filename=1", result)
        self.assertIn("option:complete_auto_complete=\n", result)
        self.assertIn("attached", result)

    def test_suggestions_only(self):
        result = self.run_loader(0, 1).stdout
        self.assertIn("option:highlight_syntax=\n", result)
        self.assertIn("option:complete_auto_complete=1", result)
        self.assertIn("attached", result)

    def test_both_enabled(self):
        result = self.run_loader(1, 1).stdout
        self.assertIn("option:highlight_syntax=1", result)
        self.assertIn("option:complete_auto_complete=1", result)
        self.assertIn("attached", result)

    def test_existing_user_editor_is_not_reconfigured(self):
        result = self.run_loader(1, 1, existing=True).stdout
        self.assertNotIn("loaded:", result)
        self.assertNotIn("option:", result)

    def test_missing_dependency_keeps_bash_usable(self):
        result = self.run_loader(1, 0, installed=False)
        self.assertIn("install ble.sh", result.stderr)
        self.assertNotIn("loaded:", result.stdout)

    def test_palette_and_exit_marker(self):
        palette = ":".join(["#ABCDEF"] * 8)
        result = self.run_loader(1, 1, palette=palette, smart=True).stdout
        self.assertIn("face:-s auto_complete fg=#ABCDEF", result)
        self.assertIn("face:-s argument_option fg=#ABCDEF", result)
        self.assertIn("option:exec_errexit_mark=", result)
        default = self.run_loader(1, 1).stdout
        self.assertIn("face:-s auto_complete fg=#8A8A8A", default)
        self.assertNotIn("option:exec_errexit_mark=", default)

    def test_explicit_exit_marker_preference(self):
        result = self.run_loader(1, 1, hide_exit=True).stdout
        self.assertIn("option:exec_errexit_mark=", result)
        existing = self.run_loader(1, 1, hide_exit=True, existing=True).stdout
        self.assertNotIn("option:exec_errexit_mark=", existing)
        disabled = self.run_loader(0, 0, hide_exit=True).stdout
        self.assertNotIn("loaded:", disabled)

    def test_invalid_palette_is_not_applied(self):
        palette = ":".join(["#ABCDEF"] * 7 + ["bad;command"])
        result = self.run_loader(1, 1, palette=palette).stdout
        self.assertNotIn("face:", result)
        self.assertIn("attached", result)

    def test_noninteractive_does_not_load(self):
        self.assertNotIn("loaded:", self.run_loader(1, 1, interactive=False).stdout)


if __name__ == "__main__":
    unittest.main(verbosity=2)
