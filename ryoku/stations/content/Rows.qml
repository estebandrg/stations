pragma ComponentBehavior: Bound

import QtQuick
import Ryoku.PluginKit.Singletons

// Encabezado y un interruptor por función.
Column {
    id: root

    property var service
    property real s: 1

    readonly property var values: service ? service.values : ({})

    spacing: 8 * root.s

    Text {
        text: "Stations"
        color: Theme.bright
        font.family: Theme.display
        font.pixelSize: 16 * root.s
    }

    Text {
        width: root.width
        elide: Text.ElideRight
        text: {
            if (!root.service || !root.service.configured)
                return "Sin configurar: abrí stations en una terminal";
            if (root.values.daemon !== "ok")
                return "Daemon detenido";
            return (root.service.linked ? "Conectado con " : "Sin conexión con ") + root.values.peer;
        }
        color: Theme.dim
        font.family: Theme.font
        font.pixelSize: 12 * root.s
    }

    Item {
        width: root.width
        height: 24 * root.s

        Text {
            anchors.verticalCenter: parent.verticalCenter
            text: "Salida de audio"
            color: Theme.bright
            font.family: Theme.font
            font.pixelSize: 13 * root.s
        }

        Text {
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            text: root.values.output === "notebook" ? "‹ Notebook ›" : "‹ PC ›"
            color: Theme.accent
            font.family: Theme.font
            font.pixelSize: 12 * root.s
        }

        MouseArea {
            anchors.fill: parent
            onClicked: if (root.service) root.service.switchOutput()
        }
    }

    Repeater {
        model: [
            { key: "kvm", label: "Teclado y mouse" },
            { key: "audio", label: "Audio" },
            { key: "mic", label: "Micrófono" },
            { key: "clip", label: "Portapapeles" },
            { key: "notify", label: "Notificaciones" }
        ]

        delegate: Item {
            id: row

            required property var modelData
            readonly property string state: root.values[modelData.key] ?? "off"

            width: root.width
            height: 24 * root.s

            Text {
                anchors.verticalCenter: parent.verticalCenter
                text: row.modelData.label
                color: row.state === "off" ? Theme.dim : Theme.bright
                font.family: Theme.font
                font.pixelSize: 13 * root.s
            }

            Text {
                anchors.right: parent.right
                anchors.verticalCenter: parent.verticalCenter
                text: row.state === "ok" ? "● activo" : row.state === "off" ? "○ apagado" : "◌ sin conexión"
                color: row.state === "ok" ? Theme.accent : Theme.dim
                font.family: Theme.font
                font.pixelSize: 12 * root.s
            }

            MouseArea {
                anchors.fill: parent
                onClicked: if (root.service) root.service.toggle(row.modelData.key)
            }
        }
    }
}
