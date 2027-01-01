-- Deep Current: Amane integration for Hyprland 0.55+ Lua configuration.
-- This is loaded from ~/.config/hypr/hyprland.lua with require("deep-current").

-- The monitor picker saves its choice here. Reading it during config load makes
-- workspace 1's default monitor persistent without adding duplicate live rules.
local state_home = os.getenv("XDG_STATE_HOME")
if not state_home or state_home == "" then
    state_home = (os.getenv("HOME") or "") .. "/.local/state"
end
local monitor_state = io.open(state_home .. "/amane/main-monitor", "r")
if monitor_state then
    local main_monitor = monitor_state:read("*l")
    monitor_state:close()
    if main_monitor and main_monitor:match("^[%w_.:-]+$") then
        hl.workspace_rule({ workspace = "1", monitor = main_monitor, default = true })
        -- XWayland forgets its primary output when that monitor goes away, and
        -- Hyprland leaves workspace 1 elsewhere. Put both back when it returns.
        hl.on("monitor.added", function(monitor)
            if monitor.name == main_monitor then
                hl.exec_cmd([[sh -lc '"${XDG_CONFIG_HOME:-$HOME/.config}/amane/scripts/monitor-manager-menu" --apply-saved >>"${XDG_RUNTIME_DIR:-/tmp}/main-monitor.log" 2>&1']])
            end
        end)
    end
end


-- Windows get the theme's glowing edge: a 1px accent line, 10px corners and a
-- soft halo, where the bar and its menus have brackets. Colors follow the theme
-- picker. This loads after looks.lua, so these override it. Delete this block to
-- use your own.
-- border color, glow color and cursor theme of each theme
local themes = {
    ["default-blue"] = { "1e7a98", 0x471e7a98, "goad-os-blue" },
    ["ragebait-red"] = { "c42345", 0x47c42345, "goad-os-red" },
    ["lambda-orange"] = { "d96b27", 0x47d96b27, "goad-os-orange" },
    ["purple-nebula"] = { "7928ca", 0x477928ca, "goad-os-purple" },
}
local theme = themes["default-blue"]
local theme_state = io.open(state_home .. "/amane/theme", "r")
if theme_state then
    theme = themes[theme_state:read("*l")] or theme
    theme_state:close()
end
local border_active = "rgba(" .. theme[1] .. "99)"
local border_inactive = "rgba(" .. theme[1] .. "47)"
local glow = theme[2]
local cursor_theme = theme[3]
hl.config({
    general = {
        border_size = 1,
        col = {
            active_border = border_active,
            inactive_border = border_inactive,
        },
    },
    decoration = {
        rounding = 10,
        rounding_power = 2,
        shadow = {
            enabled = true,
            range = 26,
            render_power = 3,
            color = glow,
            color_inactive = 0x73000000,
        },
    },
})

-- The Goad-OS cursor theme, once install.sh has built it. This covers apps
-- started from now on; scripts/apply-theme switches the running session. XCursor
-- gets the fixed name "goad-os", a link that apply-theme points at the color.
-- Delete this block and the cursor block in apply-theme to use your own.
local icons = (os.getenv("HOME") or "") .. "/.local/share/icons/"
local cursor_manifest = io.open(icons .. cursor_theme .. "/manifest.hl", "r")
if cursor_manifest then
    cursor_manifest:close()
    local cursor_alias = io.open(icons .. "goad-os/index.theme", "r")
    if cursor_alias then
        cursor_alias:close()
    end
    hl.env("XCURSOR_THEME", cursor_alias and "goad-os" or cursor_theme)
    hl.env("HYPRCURSOR_THEME", cursor_theme)
end

-- The Goad-OS calculator floats over the tiles and opens from a calculator key.
-- (The notepad, goad-notepad, tiles like any other window.)
hl.window_rule({
    name = "deep-current-calculator",
    match = { class = "^goad-calc$" },
    float = true,
    center = true,
})
hl.bind("XF86Calculator", hl.dsp.exec_cmd([[sh -lc '"${XDG_BIN_HOME:-$HOME/.local/bin}/goad-calc"']]))

-- Use the Qt 6 configuration tool for Qt applications.
hl.env("QT_QPA_PLATFORMTHEME", "qt6ct")

hl.layer_rule({
    name = "deep-current-amane-bar-blur",
    match = { namespace = "^amane-bar$" },
    blur = true,
    blur_popups = true,
    ignore_alpha = 0.12,
    xray = false,
    -- The bar animates itself. Its window is tall enough to hold the center
    -- menu, so a compositor slide would move it by that whole height.
    no_anim = true,
})

-- The live wallpaper is a background layer made by goad-wall. The slide the
-- layers get below would move it onto the screen every time it is shown again.
hl.layer_rule({
    name = "deep-current-live-wallpaper",
    match = { namespace = "^goad-wall$" },
    no_anim = true,
})

-- Blur translucent Rofi menus and Mako notification surfaces.
hl.layer_rule({
    name = "deep-current-rofi-blur",
    match = { namespace = "^rofi$" },
    blur = true,
    blur_popups = true,
    ignore_alpha = 0.05,
    xray = false,
})
hl.layer_rule({
    name = "deep-current-mako-blur",
    match = { namespace = "^mako$" },
    blur = true,
    blur_popups = true,
    ignore_alpha = 0.05,
    xray = false,
})

hl.curve("deepCurrentBarSpring", {
    type = "spring",
    mass = 1.0,
    stiffness = 220.0,
    dampening = 13.0,
})
hl.animation({ leaf = "layers", enabled = true, speed = 1.0, spring = "deepCurrentBarSpring", style = "slide top" })
hl.animation({ leaf = "layersIn", enabled = true, speed = 1.0, spring = "deepCurrentBarSpring", style = "slide top" })
hl.animation({ leaf = "layersOut", enabled = true, speed = 1.0, spring = "deepCurrentBarSpring", style = "slide top" })

hl.curve("deepCurrentWorkspaceSpring", {
    type = "spring",
    mass = 1.0,
    stiffness = 90.0,
    dampening = 14.0,
})
hl.animation({ leaf = "workspaces", enabled = true, speed = 7.0, spring = "deepCurrentWorkspaceSpring", style = "slidefade 24%" })
hl.animation({ leaf = "workspacesIn", enabled = true, speed = 7.0, spring = "deepCurrentWorkspaceSpring", style = "slidefade 24%" })
hl.animation({ leaf = "workspacesOut", enabled = true, speed = 7.0, spring = "deepCurrentWorkspaceSpring", style = "slidefade 24%" })

hl.unbind("SUPER + SPACE")
hl.bind("SUPER + SPACE", hl.dsp.exec_cmd([[sh -lc '"${XDG_CONFIG_HOME:-$HOME/.config}/amane/scripts/rofi-single" -show drun']]))
hl.bind("SUPER + O", hl.dsp.exec_cmd([[sh -lc '"${XDG_CONFIG_HOME:-$HOME/.config}/amane/scripts/power-profile-menu"']]))
hl.bind("SUPER + W", hl.dsp.exec_cmd([[sh -lc '"${XDG_CONFIG_HOME:-$HOME/.config}/amane/scripts/wallpaper-menu"']]))
hl.bind("SUPER + I", hl.dsp.exec_cmd([[sh -lc '"${XDG_BIN_HOME:-$HOME/.local/bin}/amane-shell" settings']]))

-- Start Mako and Hyprpaper when those packages are installed.
hl.on("hyprland.start", function()
    hl.exec_cmd([[sh -lc 'CFG="${XDG_CONFIG_HOME:-$HOME/.config}"; "$CFG/amane/scripts/start-amane-services"']])
end)
