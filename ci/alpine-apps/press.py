# press.py LABEL SECONDS (store.sh): presses the button named LABEL in Bazaar's window, through the
# accessibility tree a screen reader uses, trying for SECONDS; exits 1 when it never shows.
import sys
import time

import gi

gi.require_version("Atspi", "2.0")
from gi.repository import Atspi  # noqa: E402


def buttons(node, depth=0):
    if node is None or depth > 60:
        return
    if "button" in node.get_role_name():
        yield node
    for i in range(min(node.get_child_count(), 400)):
        try:
            yield from buttons(node.get_child_at_index(i), depth + 1)
        except Exception:  # a widget gone since it was counted
            continue


label, end = sys.argv[1], time.time() + float(sys.argv[2])
Atspi.init()
while time.time() < end:
    desktop = Atspi.get_desktop(0)
    for i in range(desktop.get_child_count()):
        app = desktop.get_child_at_index(i)
        if app is None or "azaar" not in (app.get_name() or ""):
            continue
        for button in buttons(app):
            states = button.get_state_set()
            if (
                (button.get_name() or "").replace("_", "") == label
                and states.contains(Atspi.StateType.SHOWING)
                and states.contains(Atspi.StateType.SENSITIVE)
            ):
                button.get_action_iface().do_action(0)
                sys.exit(0)
    time.sleep(4)
print(f"press.py: no button {label}", file=sys.stderr)
sys.exit(1)
