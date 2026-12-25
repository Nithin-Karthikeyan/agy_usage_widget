/*
 * AI Usage Monitor — GNOME Shell 42 Extension (legacy GJS `imports.*` API).
 *
 * WHY legacy `imports.*` instead of ES modules (`import ... from`)?
 * This laptop runs GNOME Shell 42.9, which predates GNOME 45's ESM switch.
 * It also ships libsoup 2.4 (`Soup.Session.queue_message`), NOT Soup 3.0.
 *
 * ARCHITECTURE:
 * This extension is a pure THIN CLIENT. It never spawns `agy`, never parses
 * CLI output, and never touches SQLite. It simply fetches `/v1/status` from
 * our local Rust daemon (`agy-usage-d`) and renders it natively.
 */

'use strict';

imports.gi.versions.Soup = '2.4';

const { GLib, GObject, St, Clutter, Soup, Shell } = imports.gi;
const Main = imports.ui.main;
const PanelMenu = imports.ui.panelMenu;
const PopupMenu = imports.ui.popupMenu;
const ExtensionUtils = imports.misc.extensionUtils;

const BLUR_EFFECT_NAME = 'agy-usage-blur';

function formatCountdown(seconds) {
    if (seconds === null || seconds === undefined)
        return 'no active timer';
    if (seconds <= 0)
        return 'resetting...';

    const days = Math.floor(seconds / 86400);
    const hours = Math.floor((seconds % 86400) / 3600);
    const mins = Math.floor((seconds % 3600) / 60);

    if (days > 0)
        return `${days}d ${hours}h`;
    if (hours > 0)
        return `${hours}h ${mins}m`;
    return `${Math.max(1, mins)}m`;
}

function formatCompactCountdown(seconds) {
    if (seconds === null || seconds === undefined)
        return '';
    if (seconds <= 0)
        return '0m';
    const hours = Math.floor(seconds / 3600);
    const mins = Math.floor((seconds % 3600) / 60);
    if (hours >= 1)
        return `${hours}h`;
    return `${Math.max(1, mins)}m`;
}

function formatTokens(count) {
    if (!count || count <= 0)
        return '0 tok';
    if (count >= 1000000)
        return `${(count / 1000000).toFixed(1)}M tok`;
    if (count >= 1000)
        return `${(count / 1000).toFixed(1)}k tok`;
    return `${count} tok`;
}

function secondsUntilIso(isoString) {
    if (!isoString)
        return null;
    const targetMs = Date.parse(isoString);
    if (Number.isNaN(targetMs))
        return null;
    return Math.max(0, Math.floor((targetMs - Date.now()) / 1000));
}

function applyOptionalBlur(actor, enabled) {
    if (!actor)
        return;

    const existing = actor.get_effect(BLUR_EFFECT_NAME);
    if (!enabled) {
        if (existing)
            actor.remove_effect(existing);
        return;
    }

    if (existing)
        return;

    try {
        // Native GNOME Shell GPU blur — works even without Blur my Shell.
        const effect = new Shell.BlurEffect({
            brightness: 0.9,
            sigma: 24,
            mode: Shell.BlurMode.BACKGROUND,
        });
        actor.add_effect_with_name(BLUR_EFFECT_NAME, effect);
    } catch (_err) {
        // Fallback gracefully to alpha translucency if BlurEffect is unsupported.
    }
}

function drawRoundedRect(cr, x, y, width, height, radius) {
    if (width <= 0 || height <= 0)
        return;
    const r = Math.min(radius, width / 2, height / 2);
    cr.newSubPath();
    cr.arc(x + width - r, y + r, r, -Math.PI / 2, 0);
    cr.arc(x + width - r, y + height - r, r, 0, Math.PI / 2);
    cr.arc(x + r, y + height - r, r, Math.PI / 2, Math.PI);
    cr.arc(x + r, y + r, r, Math.PI, (3 * Math.PI) / 2);
    cr.closePath();
}

function fillColorForPercent(percent) {
    if (percent <= 20)
        return [251 / 255, 73 / 255, 52 / 255, 0.96];   // critical red
    if (percent <= 45)
        return [250 / 255, 189 / 255, 47 / 255, 0.96];  // warning amber
    return [142 / 255, 192 / 255, 124 / 255, 0.95];     // healthy green
}

function buildProgressBar(fraction, percent) {
    const clamped = Math.max(0, Math.min(1, fraction || 0));

    // St.DrawingArea draws directly in exact allocated surface coordinates,
    // avoiding Clutter allocation/scaling bugs that caused 100% bars to stop short.
    const area = new St.DrawingArea({
        style_class: 'agy-bar-track',
        x_expand: true,
        y_align: Clutter.ActorAlign.CENTER,
        height: 6,
    });

    area.connect('repaint', (widget) => {
        const [width, height] = widget.get_surface_size();
        if (width <= 0 || height <= 0)
            return;

        const cr = widget.get_context();
        const radius = height / 2;

        // Clip to the full pill track so tiny values (e.g. 1%) stay cleanly rounded.
        drawRoundedRect(cr, 0, 0, width, height, radius);
        cr.setSourceRGBA(1, 1, 1, 0.16);
        cr.fillPreserve();
        cr.clip();

        // 0% -> completely empty; 100% -> exact full `width`; linear in between.
        let fillWidth = 0;
        if (clamped >= 0.999)
            fillWidth = width;
        else if (clamped > 0)
            fillWidth = Math.max(1, width * clamped);

        if (fillWidth > 0) {
            const [r, g, b, a] = fillColorForPercent(percent);
            drawRoundedRect(cr, 0, 0, fillWidth, height, radius);
            cr.setSourceRGBA(r, g, b, a);
            cr.fill();
        }

        cr.$dispose();
    });

    return area;
}

function populateUsageCard(container, statusData, isOffline, onRefresh) {
    container.destroy_all_children();

    // Header row
    const header = new St.BoxLayout({
        style_class: 'agy-header-row',
        x_expand: true,
    });
    const title = new St.Label({
        text: 'AI Usage',
        style_class: 'agy-title',
        x_expand: true,
        y_align: Clutter.ActorAlign.CENTER,
    });
    header.add_child(title);

    if (onRefresh) {
        const refreshBtn = new St.Button({
            label: '↻',
            style_class: 'agy-badge',
            reactive: true,
            can_focus: true,
        });
        refreshBtn.connect('clicked', () => onRefresh());
        header.add_child(refreshBtn);
    } else {
        header.add_child(new St.Label({
            text: isOffline ? 'OFFLINE' : 'AGY',
            style_class: 'agy-badge',
            y_align: Clutter.ActorAlign.CENTER,
        }));
    }
    container.add_child(header);

    if (isOffline || !statusData) {
        container.add_child(new St.Label({
            text: 'Daemon unreachable (agy-usage-d)',
            style_class: 'agy-muted',
        }));
        container.add_child(new St.Label({
            text: 'Start the daemon — UI recovers automatically.',
            style_class: 'agy-muted',
        }));
        return;
    }

    const providers = statusData.providers || [];
    if (providers.length === 0) {
        container.add_child(new St.Label({
            text: 'Waiting for first provider poll...',
            style_class: 'agy-muted',
        }));
    }

    for (const provider of providers) {
        const headerRow = new St.BoxLayout({ x_expand: true });
        headerRow.add_child(new St.Label({
            text: provider.provider.toUpperCase(),
            style_class: 'agy-group-title',
            x_expand: true,
        }));
        if (provider.stale) {
            headerRow.add_child(new St.Label({
                text: 'stale',
                style_class: 'agy-badge',
            }));
        }
        container.add_child(headerRow);

        const burnMap = {};
        for (const br of provider.burn_rates || [])
            burnMap[br.bucket_id] = br;

        const snapshot = provider.snapshot;
        if (!snapshot || !snapshot.groups || snapshot.groups.length === 0) {
            container.add_child(new St.Label({
                text: provider.last_error || 'No quota buckets reported.',
                style_class: 'agy-muted',
            }));
            continue;
        }

        for (const group of snapshot.groups) {
            container.add_child(new St.Label({
                text: group.name,
                style_class: 'agy-group-name',
            }));

            for (const bucket of group.buckets || []) {
                const block = new St.BoxLayout({
                    vertical: true,
                    style_class: 'agy-bucket-block',
                    x_expand: true,
                });

                const pct = Math.round(
                    Math.max(0, Math.min(1, bucket.remaining_fraction || 0)) * 100
                );
                const row = new St.BoxLayout({ x_expand: true });
                row.add_child(new St.Label({
                    text: bucket.window === '5h' ? '5h Window' : 'Weekly',
                    style_class: 'agy-bucket-label',
                    x_expand: true,
                }));
                row.add_child(new St.Label({
                    text: `${pct}% left`,
                    style_class: 'agy-bucket-pct',
                }));
                block.add_child(row);
                block.add_child(buildProgressBar(bucket.remaining_fraction, pct));

                const secs = secondsUntilIso(bucket.reset_time);
                let metaText = bucket.reset_time
                    ? `resets in ${formatCountdown(secs)}`
                    : 'full / no reset timer';

                const burn = burnMap[bucket.id];
                if (burn && burn.will_exhaust_before_reset && burn.seconds_to_exhaustion !== null)
                    metaText += ` · cap in ${formatCountdown(burn.seconds_to_exhaustion)}`;

                block.add_child(new St.Label({
                    text: metaText,
                    style_class: 'agy-muted',
                }));

                container.add_child(block);
            }
        }
    }

    // Active Tasks section
    container.add_child(new St.Widget({ style_class: 'agy-divider', x_expand: true }));

    const tasks = statusData.active_tasks || [];
    const running = tasks.filter(t => t.status === 'running');
    container.add_child(new St.Label({
        text: `Active Tasks (${running.length})`,
        style_class: 'agy-group-title',
    }));

    if (running.length === 0) {
        container.add_child(new St.Label({
            text: 'No running tasks reported.',
            style_class: 'agy-muted',
        }));
    } else {
        for (const task of running.slice(0, 5)) {
            const taskRow = new St.BoxLayout({
                vertical: true,
                style_class: 'agy-bucket-block',
            });
            const titleLine = new St.BoxLayout({ style_class: 'agy-task-row' });
            titleLine.add_child(new St.Label({
                text: '●',
                style_class: 'agy-task-dot',
                y_align: Clutter.ActorAlign.CENTER,
            }));
            titleLine.add_child(new St.Label({
                text: task.title,
                style_class: 'agy-task-title',
            }));
            taskRow.add_child(titleLine);
            taskRow.add_child(new St.Label({
                text: `${task.model} · ${formatTokens(task.tokens_used)}`,
                style_class: 'agy-muted',
            }));
            container.add_child(taskRow);
        }
    }
}

const AgyIndicator = GObject.registerClass(
class AgyIndicator extends PanelMenu.Button {
    _init(onRefresh, enableBlur) {
        super._init(0.0, 'AI Usage Monitor');

        this._box = new St.BoxLayout({ style_class: 'agy-panel-box' });
        this._icon = new St.Label({
            text: '✦',
            y_align: Clutter.ActorAlign.CENTER,
        });
        this._label = new St.Label({
            text: '…',
            style_class: 'agy-panel-label',
            y_align: Clutter.ActorAlign.CENTER,
        });
        this._box.add_child(this._icon);
        this._box.add_child(this._label);
        this.add_child(this._box);

        // Add the card directly to `this.menu.box` (NOT inside a non-reactive
        // PopupBaseMenuItem, which triggers GNOME's `:insensitive` text dimming).
        this._card = new St.BoxLayout({
            vertical: true,
            style_class: 'agy-dropdown-container',
            x_expand: true,
        });
        this.menu.box.add_child(this._card);

        this._onRefresh = onRefresh;
        this.setBlur(enableBlur);
        this.update(null, true);
    }

    setBlur(enabled) {
        applyOptionalBlur(this.menu.box, enabled);
    }

    update(statusData, isOffline) {
        if (isOffline || !statusData) {
            this._label.set_text('offline');
            this._label.add_style_class_name('agy-panel-stale');
        } else if (statusData.primary) {
            const p = statusData.primary;
            const compact = formatCompactCountdown(p.seconds_until_reset);
            this._label.set_text(compact ? `${p.remaining_percent}% · ${compact}` : `${p.remaining_percent}%`);
            if (p.stale)
                this._label.add_style_class_name('agy-panel-stale');
            else
                this._label.remove_style_class_name('agy-panel-stale');
        } else {
            this._label.set_text('--');
            this._label.remove_style_class_name('agy-panel-stale');
        }

        populateUsageCard(this._card, statusData, isOffline, this._onRefresh);
    }
});

class DesktopWidget {
    constructor(enableBlur) {
        this._actor = new St.BoxLayout({
            vertical: true,
            style_class: 'agy-desktop-widget agy-translucent-surface',
            reactive: false,
            can_focus: false,
        });
        this._monitorSignalId = 0;
        this._syncThemeColor();
        this.setBlur(enableBlur);
        this.update(null, true);

        Main.layoutManager._backgroundGroup.add_child(this._actor);
        this._reposition();
        this._monitorSignalId = Main.layoutManager.connect(
            'monitors-changed',
            () => this._reposition()
        );
    }

    _syncThemeColor() {
        try {
            const fg = Main.panel.get_theme_node().get_foreground_color();
            const luminance = (0.2126 * fg.red + 0.7152 * fg.green + 0.0722 * fg.blue) / 255.0;
            if (luminance >= 0.45) {
                this._actor.set_style(
                    `color: rgba(${fg.red}, ${fg.green}, ${fg.blue}, 0.95);`
                );
            } else {
                this._actor.set_style('color: rgba(242, 242, 242, 0.95);');
            }
        } catch (_err) {
            this._actor.set_style('color: rgba(242, 242, 242, 0.95);');
        }
    }

    _reposition() {
        const monitor = Main.layoutManager.primaryMonitor;
        if (!monitor)
            return;
        // Anchor cleanly in the lower-left corner, well clear of the bottom dock.
        const marginLeft = 24;
        const marginBottom = 72;
        const [, natHeight] = this._actor.get_preferred_height(310);
        const y = Math.max(40, monitor.y + monitor.height - natHeight - marginBottom);
        this._actor.set_position(monitor.x + marginLeft, y);
    }

    setBlur(enabled) {
        applyOptionalBlur(this._actor, enabled);
    }

    update(statusData, isOffline) {
        this._syncThemeColor();
        populateUsageCard(this._actor, statusData, isOffline, null);
        this._reposition();
    }

    destroy() {
        if (this._monitorSignalId) {
            Main.layoutManager.disconnect(this._monitorSignalId);
            this._monitorSignalId = 0;
        }
        if (this._actor) {
            this._actor.destroy();
            this._actor = null;
        }
    }
}

class Extension {
    constructor() {
        this._settings = null;
        this._settingsSignals = [];
        this._session = null;
        this._pollTimerId = 0;
        this._indicator = null;
        this._widget = null;
        this._lastData = null;
        this._lastOffline = true;
    }

    enable() {
        this._settings = ExtensionUtils.getSettings('org.gnome.shell.extensions.agy-usage');
        this._session = new Soup.Session();
        this._session.timeout = 3;

        this._syncSurfaces();

        // React immediately to preference changes without reloading GNOME Shell.
        const keys = [
            'show-panel-indicator',
            'show-desktop-widget',
            'enable-blur',
            'poll-interval-seconds',
            'daemon-url',
        ];
        for (const key of keys) {
            const id = this._settings.connect(`changed::${key}`, () => {
                if (key === 'poll-interval-seconds') {
                    this._restartTimer();
                } else if (key === 'daemon-url') {
                    this._fetchStatus();
                } else {
                    this._syncSurfaces();
                }
            });
            this._settingsSignals.push(id);
        }

        this._fetchStatus();
        this._restartTimer();
    }

    _syncSurfaces() {
        const showPanel = this._settings.get_boolean('show-panel-indicator');
        const showWidget = this._settings.get_boolean('show-desktop-widget');
        const enableBlur = this._settings.get_boolean('enable-blur');

        if (showPanel && !this._indicator) {
            this._indicator = new AgyIndicator(() => this._fetchStatus(), enableBlur);
            Main.panel.addToStatusArea('agy-usage-indicator', this._indicator, 0, 'right');
            this._indicator.update(this._lastData, this._lastOffline);
        } else if (!showPanel && this._indicator) {
            this._indicator.destroy();
            this._indicator = null;
        } else if (this._indicator) {
            this._indicator.setBlur(enableBlur);
        }

        if (showWidget && !this._widget) {
            this._widget = new DesktopWidget(enableBlur);
            this._widget.update(this._lastData, this._lastOffline);
        } else if (!showWidget && this._widget) {
            this._widget.destroy();
            this._widget = null;
        } else if (this._widget) {
            this._widget.setBlur(enableBlur);
        }
    }

    _restartTimer() {
        if (this._pollTimerId) {
            GLib.Source.remove(this._pollTimerId);
            this._pollTimerId = 0;
        }

        const interval = Math.max(2, this._settings.get_int('poll-interval-seconds'));
        this._pollTimerId = GLib.timeout_add_seconds(
            GLib.PRIORITY_DEFAULT,
            interval,
            () => {
                this._fetchStatus();
                return GLib.SOURCE_CONTINUE;
            }
        );
    }

    _fetchStatus() {
        if (!this._session || !this._settings)
            return;

        const baseUrl = this._settings.get_string('daemon-url').replace(/\/+$/, '');
        const url = `${baseUrl}/v1/status`;
        const message = Soup.Message.new('GET', url);
        if (!message) {
            this._applyState(null, true);
            return;
        }

        // Async Soup 2.4 request — never blocks the GNOME Shell compositor thread.
        this._session.queue_message(message, (_session, msg) => {
            if (!this._settings)
                return;

            if (msg.status_code !== 200 || !msg.response_body || !msg.response_body.data) {
                this._applyState(null, true);
                return;
            }

            try {
                const parsed = JSON.parse(msg.response_body.data);
                this._applyState(parsed, false);
            } catch (_err) {
                this._applyState(null, true);
            }
        });
    }

    _applyState(data, isOffline) {
        this._lastData = data;
        this._lastOffline = isOffline;
        if (this._indicator)
            this._indicator.update(data, isOffline);
        if (this._widget)
            this._widget.update(data, isOffline);
    }

    disable() {
        // Strict cleanup prevents leaked timers, HTTP callbacks, or ghost panel icons.
        if (this._pollTimerId) {
            GLib.Source.remove(this._pollTimerId);
            this._pollTimerId = 0;
        }

        if (this._session) {
            this._session.abort();
            this._session = null;
        }

        if (this._settings) {
            for (const id of this._settingsSignals)
                this._settings.disconnect(id);
            this._settingsSignals = [];
            this._settings = null;
        }

        if (this._indicator) {
            this._indicator.destroy();
            this._indicator = null;
        }

        if (this._widget) {
            this._widget.destroy();
            this._widget = null;
        }

        this._lastData = null;
        this._lastOffline = true;
    }
}

function init() {
    return new Extension();
}
