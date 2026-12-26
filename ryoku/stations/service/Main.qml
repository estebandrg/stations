pragma ComponentBehavior: Bound

import QtQuick
import Quickshell.Io

// Lee «stations state» y aplica los interruptores. No tiene interfaz.
Item {
    id: svc

    property var pluginApi
    property var values: ({})

    readonly property string ctl: pluginApi ? pluginApi.pluginDir + "/bin/stations-ctl" : ""
    readonly property bool configured: values.configured === "yes"
    readonly property bool linked: values.link === "ok"

    function toggle(name) {
        if (!svc.configured || setter.running)
            return;
        setter.command = [svc.ctl, svc.values[name] === "off" ? "on" : "off", name];
        setter.running = true;
    }

    function switchOutput() {
        if (!svc.configured || setter.running)
            return;
        setter.command = [svc.ctl, "output", svc.values.output === "notebook" ? "pc" : "notebook"];
        setter.running = true;
    }

    function refresh() {
        if (svc.ctl !== "" && !reader.running)
            reader.running = true;
    }

    Process {
        id: reader
        command: [svc.ctl, "state"]
        stdout: StdioCollector {
            onStreamFinished: {
                const next = {};
                for (const line of this.text.split("\n")) {
                    const at = line.indexOf("=");
                    if (at > 0)
                        next[line.slice(0, at)] = line.slice(at + 1);
                }
                svc.values = next;
            }
        }
    }

    Process {
        id: setter
        onExited: svc.refresh()
    }

    Timer {
        interval: 3000
        running: svc.ctl !== ""
        repeat: true
        triggeredOnStart: true
        onTriggered: svc.refresh()
    }
}
