#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
set -euo pipefail

usage() {
    cat <<'EOF'
Usage: ./install.sh [--replace-conflicts] [--system-greeter]

  --replace-conflicts  Comment out recognized competing Hyprland startup lines
                       (Waybar/Eww/AGS/Quickshell/HyprPanel, alternate
                       notification daemons, wallpaper daemons) and launcher
                       bindings (Wofi/Tofi/Fuzzel/Bemenu).
  --system-greeter     Install the themed tuigreet greeter to /etc/greetd, backing
                       up /etc/greetd/config.toml. Requires sudo, greetd and
                       greetd-tuigreet 0.11 or newer.
  -h, --help           Show this help.

Run it as your normal user, not with sudo.

The installer builds Amane, installs its user configuration, and reports
likely conflicts and missing tools. Your own Hyprland, Qt and Fastfetch
settings files are only installed if you don't have them. It does not install
or uninstall packages, or disable system services.
EOF
}

REPLACE_CONFLICTS=0
SYSTEM_GREETER=0
for arg in "$@"; do
    case "$arg" in
        --replace-conflicts) REPLACE_CONFLICTS=1 ;;
        --system-greeter) SYSTEM_GREETER=1 ;;
        -h|--help) usage; exit 0 ;;
        *) printf 'Unknown option: %s\n' "$arg" >&2; usage >&2; exit 2 ;;
    esac
done

if (( EUID == 0 )); then
    printf 'Run this installer as your normal user, not as root or with sudo. It asks for sudo itself when it needs it. No files were changed.\n' >&2
    exit 1
fi

ROOT="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"

# Validate optional system-level inputs before building or modifying user files.
if (( SYSTEM_GREETER )); then
    greeter_error=''
    for file in config.toml tuigreet.toml greeter; do
        [[ -f "$ROOT/greetd/$file" ]] || greeter_error="greetd/$file is missing from this checkout."
    done
    if [[ -z "$greeter_error" ]]; then
        if [[ ! -f /etc/greetd/config.toml ]]; then
            greeter_error='Cannot find /etc/greetd/config.toml. Install greetd first.'
        elif ! command -v tuigreet >/dev/null 2>&1; then
            greeter_error='tuigreet was not found. Install greetd-tuigreet first.'
        elif [[ "$(tuigreet --help 2>&1)" != *--matrix-colors* ]]; then
            greeter_error='This tuigreet is too old. The themed greeter needs version 0.11 or newer.'
        elif ! command -v start-hyprland >/dev/null 2>&1; then
            greeter_error='start-hyprland was not found. Install or update Hyprland first.'
        elif ! id greeter >/dev/null 2>&1; then
            greeter_error='The greeter user does not exist.'
        fi
    fi
    if [[ -n "$greeter_error" ]]; then
        printf 'The --system-greeter option is unavailable: %s No files were changed.\n' "$greeter_error" >&2
        exit 1
    fi
fi

CONFIG_HOME="${XDG_CONFIG_HOME:-$HOME/.config}"
STATE_HOME="${XDG_STATE_HOME:-$HOME/.local/state}"
BIN_HOME="${XDG_BIN_HOME:-$HOME/.local/bin}"
BACKUP_ROOT="$STATE_HOME/goad-os-backups/$(date +%Y%m%d-%H%M%S)-$$"
HYPR_HOME="$CONFIG_HOME/hypr"
AMANE_HOME="$CONFIG_HOME/amane"

if ! command -v cargo >/dev/null 2>&1; then
    printf 'Rust and Cargo are required to build Amane. Install them, then rerun this installer.\n' >&2
    exit 1
fi

backup_file() {
    local target="$1" key="$2" saved
    saved="$BACKUP_ROOT/$key"
    [[ -e "$target" || -L "$target" ]] || return 0
    [[ -e "$saved" || -L "$saved" ]] && return 0
    mkdir -p "$(dirname -- "$saved")"
    cp -a -- "$target" "$saved"
    printf '  backup: %s\n' "$saved"
}

# Use before editing a file in place. Unlike backup_file, this saves the contents
# even when the target is a symlink; a copy of the link would change with it.
backup_before_edit() {
    local target="$1" saved="$BACKUP_ROOT/$2"
    [[ -e "$saved" || -L "$saved" ]] && return 0
    mkdir -p "$(dirname -- "$saved")"
    cp -pL -- "$target" "$saved"
    printf '  backup: %s\n' "$saved"
}

install_file() {
    local source="$1" target="$2" key="$3" mode=644
    [[ -f "$target" ]] && cmp -s -- "$source" "$target" && return 0
    if [[ -e "$target" || -L "$target" ]]; then backup_file "$target" "$key"; fi
    [[ -x "$source" ]] && mode=755
    install -D -m "$mode" -- "$source" "$target"
    printf '  installed: %s\n' "$target"
}

# For files that hold personal settings: install one only when the user doesn't
# have it. A symlink counts as having it, even if its target is missing.
install_if_missing() {
    local source="$1" target="$2" key="$3"
    if [[ -e "$target" || -L "$target" ]]; then
        printf '  kept existing: %s\n' "$target"
        return 0
    fi
    install_file "$source" "$target" "$key"
}

# For a settings file that an older release shipped: replace it only if the
# user never changed it, meaning it matches one of the given SHA-256 sums.
# "installed_path" is a path the installer wrote into the file, and "repo_path"
# is what the repository has there; it is swapped back before comparing.
upgrade_if_unmodified() {
    local source="$1" target="$2" key="$3" installed_path="$4" repo_path="$5" sum known
    shift 5
    if [[ -f "$target" && ! -L "$target" ]]; then
        sum="$(sed "s#$installed_path#$repo_path#" "$target" | sha256sum)"
        for known in "$@"; do
            if [[ "${sum%% *}" == "$known" ]]; then
                install_file "$source" "$target" "$key"
                return 0
            fi
        done
    fi
    install_if_missing "$source" "$target" "$key"
}

# Arguments after the third name files, relative to the tree, that are handled
# with install_if_missing.
install_tree() {
    local source_dir="$1" target_dir="$2" key_root="$3" source rel name installer
    shift 3
    [[ -d "$source_dir" ]] || return 0
    while IFS= read -r -d '' source; do
        rel="${source#"$source_dir"/}"
        installer=install_file
        for name in "$@"; do
            [[ "$rel" != "$name" ]] || installer=install_if_missing
        done
        "$installer" "$source" "$target_dir/$rel" "$key_root/$rel"
    done < <(find "$source_dir" -type f -print0)
}

printf 'Building Amane, the live wallpaper daemon and the apps...\n'
# --target-dir keeps the output where the next line looks, even if Cargo is
# configured to build elsewhere. --locked keeps the versions in Cargo.lock.
TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target}"
cargo build --release --locked --manifest-path "$ROOT/Cargo.toml" --target-dir "$TARGET_DIR"
install_file "$TARGET_DIR/release/amane-shell" "$BIN_HOME/amane-shell" 'local-bin/amane-shell'
install_file "$TARGET_DIR/release/goad-wall" "$BIN_HOME/goad-wall" 'local-bin/goad-wall'
install_file "$ROOT/bin/goad-os" "$BIN_HOME/goad-os" 'local-bin/goad-os'
APPS=(goad-calc goad-notepad)
for app in "${APPS[@]}"; do
    install_file "$TARGET_DIR/release/$app" "$BIN_HOME/$app" "local-bin/$app"
done

# A live wallpaper daemon that is already running does not know designs added
# since it started, so it is replaced by the one just built.
if [[ -n "${WAYLAND_DISPLAY:-}" ]] && pgrep -u "$(id -u)" -x goad-wall >/dev/null 2>&1; then
    "$BIN_HOME/goad-os" wall --restart \
        || printf 'Run "goad-os wall --restart" to use the new live wallpapers.\n'
fi

printf 'Installing Amane user configuration...\n'
for dir in scripts rofi kitty qt hyprlock hyprfm/variants; do
    install_tree "$ROOT/$dir" "$AMANE_HOME/$dir" "config/amane/$dir"
done
for file in mako.conf mako-red.conf mako-orange.conf mako-purple.conf; do
    install_file "$ROOT/$file" "$AMANE_HOME/$file" "config/amane/$file"
done

# Kitty includes the active palette after its other color settings so the
# selected Amane colors override a user's previous palette without replacing
# their unrelated Kitty preferences.
KITTY_HOME="$CONFIG_HOME/kitty"
KITTY_CONFIG="$KITTY_HOME/kitty.conf"
mkdir -p "$KITTY_HOME"
if [[ ! -e "$KITTY_CONFIG" && ! -L "$KITTY_CONFIG" ]]; then
    install_file "$ROOT/kitty/kitty.conf" "$KITTY_CONFIG" 'config/kitty/kitty.conf'
elif ! grep -Fqx 'include amane-theme.conf' "$KITTY_CONFIG"; then
    [[ ! -e "$KITTY_CONFIG" ]] || backup_before_edit "$KITTY_CONFIG" 'config/kitty/kitty.conf'
    printf '\n# Amane selected color palette\ninclude amane-theme.conf\n' >>"$KITTY_CONFIG"
    printf '  enabled Amane color themes in %s\n' "$KITTY_CONFIG"
fi

# Themes and logo for other apps are kept up to date. Their settings files hold
# personal choices, so those are only installed when missing.
install_file "$ROOT/fastfetch/goad-os.txt" "$CONFIG_HOME/fastfetch/goad-os.txt" 'config/fastfetch/goad-os.txt'
tmp="$(mktemp)"
sed "s#~/.config/fastfetch/goad-os.txt#$CONFIG_HOME/fastfetch/goad-os.txt#" "$ROOT/fastfetch/config.jsonc" >"$tmp"
upgrade_if_unmodified "$tmp" "$CONFIG_HOME/fastfetch/config.jsonc" 'config/fastfetch/config.jsonc' \
    "$CONFIG_HOME/fastfetch/goad-os.txt" '~/.config/fastfetch/goad-os.txt' \
    4d75ad1039764995ff6d1c1998e87e65ef735b3a36cb594f1fdf3b8c53d91fe6 \
    d8612c3f04fbf92dc2b99be741cffca756375768f2f633703ff63e5b727fbf3b
rm -f -- "$tmp"

# The Goad-OS wallpapers join the picker's folder (Super+W). Until one is picked
# there, the emblem in the theme's color is shown from the next login.
for source in "$ROOT"/wallpapers/*.webp; do
    name="${source##*/}"
    install_if_missing "$source" "$HOME/Pictures/wallpapers/$name" "pictures/wallpapers/$name"
done

# App colors that follow the theme picker, installed in the saved theme so that
# reinstalling doesn't switch them back to blue. apply-theme updates them later.
ACTIVE_THEME='default-blue'
if [[ -r "$STATE_HOME/amane/theme" ]]; then
    IFS= read -r ACTIVE_THEME <"$STATE_HOME/amane/theme" || true
fi
case "$ACTIVE_THEME" in
    ragebait-red | lambda-orange | purple-nebula) ;;
    *) ACTIVE_THEME='default-blue' ;;
esac
install_file "$ROOT/hyprfm/variants/$ACTIVE_THEME.toml" "$CONFIG_HOME/hyprfm/themes/amane-teal.toml" 'config/hyprfm/themes/amane-teal.toml'
install_file "$ROOT/hyprfm/variants/$ACTIVE_THEME-light.toml" "$CONFIG_HOME/hyprfm/themes/amane-teal-light.toml" 'config/hyprfm/themes/amane-teal-light.toml'
for version in 5 6; do
    install_file "$ROOT/qt/$ACTIVE_THEME.conf" "$CONFIG_HOME/qt${version}ct/colors/amane-teal.conf" "config/qt${version}ct/colors/amane-teal.conf"
done
install_file "$ROOT/hyprlock/$ACTIVE_THEME.conf" "$HYPR_HOME/amane-lock-theme.conf" 'config/hypr/amane-lock-theme.conf'
for version in 5 6; do
    qt_file="$CONFIG_HOME/qt${version}ct/qt${version}ct.conf"
    tmp="$(mktemp)"
    sed "s#^color_scheme_path=.*#color_scheme_path=$CONFIG_HOME/qt${version}ct/colors/amane-teal.conf#" "$ROOT/qt${version}ct/qt${version}ct.conf" >"$tmp"
    install_if_missing "$tmp" "$qt_file" "config/qt${version}ct/qt${version}ct.conf"
    rm -f -- "$tmp"
done

# Every color variant, as hyprcursor and XCursor themes, in ~/.local/share/icons
# with links in ~/.icons. scripts/apply-theme picks the one to use.
printf 'Building the cursor themes...\n'
if ! command -v python3 >/dev/null 2>&1 || ! python3 "$ROOT/cursors/build.py"; then
    printf '  note: the cursor themes were not built, so your current cursor is unchanged. They need python, librsvg and cairo.\n'
fi

mkdir -p "$HYPR_HOME"
# Hyprland reads hyprland.lua in preference to hyprland.conf.
had_hyprland_lua=0
[[ -e "$HYPR_HOME/hyprland.lua" || -L "$HYPR_HOME/hyprland.lua" ]] && had_hyprland_lua=1
tmp="$(mktemp)"
sed "s#~/.config/hypr/amane-lock-theme.conf#$HYPR_HOME/amane-lock-theme.conf#" "$ROOT/hypr/hyprlock.conf" >"$tmp"
chmod 644 "$tmp"
upgrade_if_unmodified "$tmp" "$HYPR_HOME/hyprlock.conf" 'config/hypr/hyprlock.conf' \
    "$HYPR_HOME/amane-lock-theme.conf" '~/.config/hypr/amane-lock-theme.conf' \
    9c0ae8c9d9354dbdd555930537fb84ba3062caef9014bd40f9ea3212f099e95c
rm -f -- "$tmp"
if ! grep -Fq 'amane-lock-theme.conf' "$HYPR_HOME/hyprlock.conf" 2>/dev/null; then
    printf '  note: your hyprlock.conf was left as it is, so the lock screen will not follow the theme picker. See hypr/hyprlock.conf in this checkout.\n'
fi
# These hold per-user and per-machine settings, so an existing one is never
# replaced. deep-current.lua, the Amane integration, is always updated.
install_tree "$ROOT/hypr" "$HYPR_HOME" 'config/hypr' \
    hyprland.lua input.lua looks.lua monitors.lua hyprlock.conf goad-settings.lua
if (( ! had_hyprland_lua )) && [[ -f "$HYPR_HOME/hyprland.conf" ]]; then
    printf '  note: hyprland.lua was installed. Hyprland will use it instead of your hyprland.conf, so move over any settings you need.\n'
fi

if [[ -f "$HYPR_HOME/hyprland.lua" ]]; then
    if ! grep -Fq 'require("deep-current")' "$HYPR_HOME/hyprland.lua"; then
        backup_before_edit "$HYPR_HOME/hyprland.lua" 'config/hypr/hyprland.lua'
        printf '\n-- Goad OS Amane integration\nrequire("deep-current")\n' >>"$HYPR_HOME/hyprland.lua"
        printf '  enabled Amane integration in %s\n' "$HYPR_HOME/hyprland.lua"
    fi
else
    printf '  note: %s/hyprland.lua is not a readable file; add require("deep-current") to your Hyprland config to enable the bar integration.\n' "$HYPR_HOME"
fi

# What the settings menu changes in Hyprland is loaded last, so that it wins.
if [[ -f "$HYPR_HOME/hyprland.lua" ]] && ! grep -Fq 'require("goad-settings")' "$HYPR_HOME/hyprland.lua"; then
    backup_before_edit "$HYPR_HOME/hyprland.lua" 'config/hypr/hyprland.lua'
    printf '\n-- What the settings menu (Super+I) has changed. Keep this last, so its choices win.\nrequire("goad-settings")\n' >>"$HYPR_HOME/hyprland.lua"
    printf '  enabled the settings menu in %s\n' "$HYPR_HOME/hyprland.lua"
fi
if grep -Eq '^[[:space:]]*output[[:space:]]*=[[:space:]]*"auto"' "$HYPR_HOME/monitors.lua" 2>/dev/null; then
    printf '  note: your monitors.lua has output = "auto", which matches no monitor. Change it to output = "" for that rule to apply.\n'
fi

# The settings menu in app launchers.
DATA_HOME="${XDG_DATA_HOME:-$HOME/.local/share}"
install_file "$ROOT/branding/goad-g-icon-blue.svg" "$DATA_HOME/icons/hicolor/scalable/apps/goad-os-settings.svg" 'local-share/icons/goad-os-settings.svg'
tmp="$(mktemp)"
cat >"$tmp" <<DESKTOP
[Desktop Entry]
Type=Application
Name=Goad-OS Settings
Comment=Theme, wallpaper, bar, desktop, displays and system settings
Exec="$BIN_HOME/goad-os" settings
Icon=goad-os-settings
Terminal=false
Categories=Settings;
DESKTOP
chmod 644 "$tmp"
install_file "$tmp" "$DATA_HOME/applications/goad-settings.desktop" 'local-share/applications/goad-settings.desktop'
rm -f -- "$tmp"

# The Goad-OS apps in app launchers. Their icon and launcher entry are named
# after the window class they open with, and Exec gets the installed path.
for app in "${APPS[@]}"; do
    install_file "$ROOT/goad-apps/assets/$app.svg" "$DATA_HOME/icons/hicolor/scalable/apps/$app.svg" "local-share/icons/$app.svg"
    tmp="$(mktemp)"
    sed "s#^Exec=$app#Exec=\"$BIN_HOME/$app\"#" "$ROOT/goad-apps/assets/$app.desktop" >"$tmp"
    chmod 644 "$tmp"
    install_file "$tmp" "$DATA_HOME/applications/$app.desktop" "local-share/applications/$app.desktop"
    rm -f -- "$tmp"
done
# So that file managers offer the notepad under "Open with".
if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database "$DATA_HOME/applications" || true
fi

# A bar that is already running is replaced by the one just built.
if [[ -n "${WAYLAND_DISPLAY:-}" ]] && pgrep -u "$(id -u)" -x amane-shell >/dev/null 2>&1; then
    "$BIN_HOME/goad-os" bar --restart \
        || printf 'Run "goad-os bar --restart" to use the new bar.\n'
fi

# Competing tools, matched as whole names so that "ags" does not also match
# "tags" or "--flags". Single quotes: awk and grep both use this as written.
CONFLICT_NAMES='waybar|eww|ags|quickshell|hyprpanel|dunst|swaync(-client)?|swww(-daemon)?|swaybg|wofi|fuzzel|tofi(-drun|-run)?|bemenu(-run)?'
CONFLICT_PATTERN="(^|[^[:alnum:]_-])($CONFLICT_NAMES)([^[:alnum:]_-]|\$)"

scan_conflicts() {
    local found=0 tool
    printf '\nChecking common competing tools...\n'
    for tool in waybar eww ags quickshell hyprpanel dunst swaync swww swaybg wofi fuzzel tofi bemenu NetworkManager; do
        if command -v "$tool" >/dev/null 2>&1; then
            printf '  found command: %s\n' "$tool"
            found=1
        fi
    done
    for tool in waybar eww ags quickshell hyprpanel dunst swaync swww swaybg wofi fuzzel tofi bemenu; do
        if pgrep -u "${UID:-$(id -u)}" -x "$tool" >/dev/null 2>&1; then
            printf '  running process: %s\n' "$tool"
            found=1
        fi
    done
    if command -v systemctl >/dev/null 2>&1 && systemctl is-active --quiet NetworkManager.service 2>/dev/null; then
        printf '  active service: NetworkManager (Amane network menu uses systemd-networkd; no service state was changed)\n'
        found=1
    fi
    if command -v systemctl >/dev/null 2>&1 && ! systemctl is-active --quiet systemd-networkd.service 2>/dev/null; then
        printf '  note: systemd-networkd is not active; the Amane network menu may be unavailable until it is configured. The installer leaves network services unchanged.\n'
        found=1
    fi
    if [[ -f "$HYPR_HOME/hyprland.conf" ]] && grep -En '^[[:space:]]*(exec(-once)?|bind[a-z]*)[[:space:]]*=' "$HYPR_HOME/hyprland.conf" | grep -E -- "$CONFLICT_PATTERN"; then
        found=1
    fi
    if [[ -f "$HYPR_HOME/hyprland.lua" ]] && grep -En 'hl\.(exec_cmd|bind)' "$HYPR_HOME/hyprland.lua" | grep -Ev '^[0-9]+:[[:space:]]*--' | grep -E -- "$CONFLICT_PATTERN"; then
        found=1
    fi
    if (( found == 0 )); then printf '  no common conflicts detected.\n'; fi
}

if (( REPLACE_CONFLICTS )); then
    for file in "$HYPR_HOME/hyprland.conf" "$HYPR_HOME/hyprland.lua"; do
        [[ -f "$file" ]] || continue
        grep -Eq -- "$CONFLICT_PATTERN" "$file" || continue
        name="$(basename -- "$file")"
        kind=lua
        comment='--'
        if [[ "$file" == *.conf ]]; then
            kind=conf
            comment='#'
        fi
        tmp="$(mktemp)"
        # In Lua, commenting out part of a multi-line statement would break the
        # whole config. Only a line that is a complete call is edited; any other
        # match is left for the user to check.
        awk -v comment="$comment" -v kind="$kind" -v pattern="$CONFLICT_PATTERN" -v name="$name" '
            function complete_call(line,    opened, closed, copy) {
                if (line !~ /^[[:space:]]*hl\.(exec_cmd|bind|on)\(.*\)[[:space:]]*(--.*)?$/) return 0
                copy = line; opened = gsub(/\(/, "", copy)
                copy = line; closed = gsub(/\)/, "", copy)
                if (opened != closed) return 0
                copy = line; opened = gsub(/[{]/, "", copy)
                copy = line; closed = gsub(/[}]/, "", copy)
                return opened == closed
            }
            $0 ~ pattern {
                if (kind == "conf") {
                    if ($0 ~ /^[[:space:]]*(exec(-once)?|bind[a-z]*)[[:space:]]*=/) {
                        print comment " disabled by Goad OS installer: " $0
                        next
                    }
                } else if ($0 !~ /^[[:space:]]*--/) {
                    if (complete_call($0)) {
                        print comment " disabled by Goad OS installer: " $0
                        next
                    }
                    printf "  check by hand (left unchanged): %s line %d: %s\n", name, NR, $0 > "/dev/stderr"
                }
            }
            { print }
        ' "$file" >"$tmp"
        if ! cmp -s -- "$tmp" "$file"; then
            backup_before_edit "$file" "config/hypr/$name"
            # Write into the existing file to keep its permissions and any symlink.
            cat -- "$tmp" >"$file"
            printf '  disabled competing lines in %s\n' "$file"
        fi
        rm -f -- "$tmp"
    done
fi
scan_conflicts

if (( SYSTEM_GREETER )); then
    printf '\nInstalling the themed greeter (sudo)...\n'
    # The greeter runs as its own user and cannot read your home directory, so
    # it keeps a copy of the theme choice. You own that one file, which lets the
    # theme picker (scripts/apply-theme) update it without sudo.
    greeter_theme="$ACTIVE_THEME"

    # Skip the backup when nothing would change, so that reinstalling doesn't
    # leave a copy of this greeter's own config as the newest backup.
    greetd_backup=''
    if ! cmp -s -- "$ROOT/greetd/config.toml" /etc/greetd/config.toml; then
        greetd_backup="/etc/greetd/config.toml.goad-os-backup-$(date +%Y%m%d-%H%M%S)"
        sudo cp -a /etc/greetd/config.toml "$greetd_backup"
    fi
    sudo install -D -m 755 "$ROOT/greetd/greeter" /etc/greetd/goad-os/greeter
    sudo install -D -m 644 "$ROOT/greetd/tuigreet.toml" /etc/greetd/goad-os/tuigreet.toml
    printf '%s\n' "$greeter_theme" | sudo tee /etc/greetd/goad-os/theme >/dev/null
    sudo chown "$(id -u):$(id -g)" /etc/greetd/goad-os/theme
    sudo chmod 644 /etc/greetd/goad-os/theme
    # Needed to remember the last user and session.
    sudo install -d -o greeter -g "$(id -gn greeter)" -m 755 /var/cache/tuigreet
    # Switch greetd over last, once everything it points to is in place.
    sudo install -m 644 "$ROOT/greetd/config.toml" /etc/greetd/config.toml
    printf 'Installed the themed greeter (%s).\n' "$greeter_theme"
    if [[ -n "$greetd_backup" ]]; then
        printf 'The previous greetd config was backed up to %s\n' "$greetd_backup"
    else
        printf 'The greetd config was already set to this greeter, so no new backup was made.\n'
    fi
    printf 'Services were not changed. If greetd is not your display manager yet, disable the current one and enable greetd.\n'
fi

# Report missing tools by what stops working without them. Nothing is installed.
missing_tools=0
need_tool() {
    local command_name="$1" package="$2" use="$3"
    command -v "$command_name" >/dev/null 2>&1 && return 0
    if (( missing_tools == 0 )); then
        printf '\nMissing tools (package names are for Arch/CachyOS):\n'
        missing_tools=1
    fi
    printf '  %-16s package: %-22s %s\n' "$command_name" "$package" "$use"
}

check_tools() {
    local rofi_command=''
    if command -v rofi-wayland >/dev/null 2>&1; then
        rofi_command=rofi-wayland
    elif command -v rofi >/dev/null 2>&1; then
        rofi_command=rofi
    else
        need_tool rofi rofi 'all menus'
    fi
    need_tool flock util-linux 'all Rofi menus'
    need_tool jq jq 'wallpaper and monitor menus, weather, notification list'
    need_tool hyprpaper hyprpaper 'image wallpapers'
    need_tool mako mako 'notifications'
    need_tool makoctl mako 'notification list'
    need_tool notify-send libnotify 'menu messages and reminders'
    need_tool wpctl wireplumber 'audio menu and volume keys'
    need_tool pw-dump pipewire 'application volume menu'
    need_tool python3 python 'application volume menu, Google Calendar sync and cursor themes'
    need_tool xdg-open xdg-utils 'Google Calendar sign-in (optional)'
    need_tool xrandr xorg-xrandr 'main monitor for X11 apps and games'
    need_tool curl curl 'weather'
    need_tool pkexec polkit 'network link controls and settings that ask for a password'
    if ! compgen -G '/usr/lib/hyprpolkitagent*' >/dev/null \
        && ! compgen -G '/usr/lib/polkit-*/polkit-*-authentication-agent-1' >/dev/null \
        && ! compgen -G '/usr/lib/polkit-kde-authentication-agent-1' >/dev/null \
        && ! command -v lxpolkit >/dev/null 2>&1; then
        need_tool hyprpolkitagent hyprpolkitagent 'password prompts in the settings menu'
    fi
    need_tool wl-copy wl-clipboard 'copying the game launch option (optional)'
    need_tool scxctl scx-tools 'choosing a CPU scheduler (optional)'
    need_tool kitty kitty 'terminal (Super+T)'
    need_tool hyprfm hyprfm 'file manager (Super+E)'
    need_tool hyprlock hyprlock 'locking from the power menu'
    need_tool brightnessctl brightnessctl 'brightness keys'
    need_tool playerctl playerctl 'media keys'
    need_tool hyprshot hyprshot 'screenshot shortcut'
    need_tool powerprofilesctl power-profiles-daemon 'power profiles (optional)'
    need_tool mpvpaper mpvpaper 'video wallpapers (optional)'
    need_tool cava cava 'center menu visualizer (optional)'

    if ! compgen -G '/usr/share/vulkan/icd.d/*.json' >/dev/null \
        && ! compgen -G '/etc/vulkan/icd.d/*.json' >/dev/null; then
        printf '\nNote: no Vulkan driver was found, and the bar draws with Vulkan. Install the one for your GPU (vulkan-radeon, vulkan-intel or nvidia-utils).\n'
    fi
}
check_tools

printf '\nAmane is installed at %s. Log out and back in to load the Hyprland integration.\n' "$BIN_HOME/amane-shell"
if [[ -d "$BACKUP_ROOT" ]]; then
    printf 'Replaced or edited files were backed up to %s\n' "$BACKUP_ROOT"
else
    printf 'No user files needed a backup.\n'
fi
if (( ! SYSTEM_GREETER )); then
    printf 'The login screen was not installed or updated. To do that, run: ./install.sh --system-greeter\n'
fi
