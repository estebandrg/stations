import QtQuick

Item {
    id: root

    property var pluginApi
    property string density: "full"
    property real s: 1
    property real widthBudget: 320
    property bool active: false

    implicitWidth: root.widthBudget
    implicitHeight: rows.implicitHeight + 24 * root.s

    Rows {
        id: rows
        x: 12 * root.s
        y: 12 * root.s
        width: root.width - 24 * root.s
        s: root.s
        service: root.pluginApi ? root.pluginApi.mainInstance : null
    }
}
