------------------
---- MONITORS ----
------------------

-- See https://wiki.hypr.land/configuring/core/monitors/

-- An empty output matches every monitor that has no rule of its own. The
-- settings menu (Super+I) adds rules for single monitors in goad-settings.lua.
hl.monitor({
    output = "",
    mode = "highrr",
    scale = "auto",
    position = "auto",
})

hl.config({
    render = {
        direct_scanout = 1, -- 0 completely disables direct scanout
        cm_auto_hdr = 0,    -- 0 prevents automatic HDR/color profile shifting in fullscreen
    }
})
