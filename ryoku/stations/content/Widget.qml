pragma ComponentBehavior: Bound

import QtQuick
import Ryoku.PluginKit.Singletons

// En la barra es una marca que abre el panel; en el escritorio o como popout
// muestra los controles.
Item {
    id: root

    property var pluginApi
    property var screen
    property bool active: false
    property string density: "glyph"
    property real s: 1
    property real widthBudget: 0
    property bool open: false
    property real reveal: 0
    property bool tabActive: false
    signal requestClose()

    readonly property var service: pluginApi ? pluginApi.mainInstance : null
    readonly property bool glyph: density === "glyph"

    implicitWidth: glyph ? mark.implicitWidth : 280 * s
    implicitHeight: glyph ? Math.max(mark.implicitHeight, 18 * s) : rows.implicitHeight + 24 * s

    Text {
        id: mark
        visible: root.glyph
        anchors.centerIn: parent
        text: "\u25C6"
        color: root.service && root.service.linked ? Theme.accent : Theme.dim
        font.family: Theme.mono
        font.pixelSize: 13 * root.s
    }

    MouseArea {
        anchors.fill: parent
        enabled: root.glyph
        onClicked: if (root.pluginApi) root.pluginApi.togglePanel()
    }

    Rows {
        id: rows
        visible: !root.glyph
        x: 12 * root.s
        y: 12 * root.s
        width: root.width - 24 * root.s
        s: root.s
        service: root.service
    }
}
