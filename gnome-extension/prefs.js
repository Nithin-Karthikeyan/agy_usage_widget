/*
 * Preferences window for AI Usage Monitor (GNOME Shell 42 / GTK 4).
 */

'use strict';

const { Gtk, Gio } = imports.gi;
const ExtensionUtils = imports.misc.extensionUtils;

function init() {}

function buildPrefsWidget() {
    const settings = ExtensionUtils.getSettings('org.gnome.shell.extensions.agy-usage');

    const root = new Gtk.Box({
        orientation: Gtk.Orientation.VERTICAL,
        spacing: 14,
        margin_top: 20,
        margin_bottom: 20,
        margin_start: 20,
        margin_end: 20,
    });

    function addToggle(title, subtitle, key) {
        const row = new Gtk.Box({
            orientation: Gtk.Orientation.HORIZONTAL,
            spacing: 12,
        });
        const textBox = new Gtk.Box({
            orientation: Gtk.Orientation.VERTICAL,
            spacing: 2,
            hexpand: true,
        });
        textBox.append(new Gtk.Label({
            label: title,
            xalign: 0,
        }));
        textBox.append(new Gtk.Label({
            label: subtitle,
            xalign: 0,
            css_classes: ['dim-label'],
        }));
        const toggle = new Gtk.Switch({
            valign: Gtk.Align.CENTER,
        });
        settings.bind(key, toggle, 'active', Gio.SettingsBindFlags.DEFAULT);
        row.append(textBox);
        row.append(toggle);
        root.append(row);
    }

    addToggle(
        'Top Bar Indicator',
        'Show compact quota pill and translucent dropdown in the top bar.',
        'show-panel-indicator'
    );
    addToggle(
        'Pinned Desktop Widget',
        'Show an always-visible translucent quota card on the desktop background.',
        'show-desktop-widget'
    );
    addToggle(
        'Native Background Blur',
        'Use Shell.BlurEffect behind dropdown/widget (falls back to alpha glass).',
        'enable-blur'
    );

    const urlRow = new Gtk.Box({
        orientation: Gtk.Orientation.HORIZONTAL,
        spacing: 12,
    });
    urlRow.append(new Gtk.Label({ label: 'Daemon URL', hexpand: true, xalign: 0 }));
    const urlEntry = new Gtk.Entry({ width_chars: 28 });
    settings.bind('daemon-url', urlEntry, 'text', Gio.SettingsBindFlags.DEFAULT);
    urlRow.append(urlEntry);
    root.append(urlRow);

    const pollRow = new Gtk.Box({
        orientation: Gtk.Orientation.HORIZONTAL,
        spacing: 12,
    });
    pollRow.append(new Gtk.Label({
        label: 'Refresh Interval (seconds)',
        hexpand: true,
        xalign: 0,
    }));
    const spin = Gtk.SpinButton.new_with_range(2, 120, 1);
    settings.bind('poll-interval-seconds', spin, 'value', Gio.SettingsBindFlags.DEFAULT);
    pollRow.append(spin);
    root.append(pollRow);

    return root;
}
