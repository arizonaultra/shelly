"""Makes SHELLY.dlt, a dark theme for Directory Opus in the colours of the shell.

    python make.py [#accent] [out.dlt]

The colours are those of `Palette::new(dark)` in crates/shapes/src/color.rs. Opus has no glass,
so everything that is see-through there is laid over the solid colour here.
Besides the colours it sets the font of the shell and puts the icons of icons.py first.
Toolbars, sounds and pictures stay as they are.
"""
import colorsys
import io
import sys
import xml.etree.ElementTree as ET
import zipfile
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont


def rgb(h):
    h = h.lstrip("#")
    return tuple(int(h[i : i + 2], 16) / 255 for i in (0, 2, 4))


def hx(c):
    return "#" + "".join(f"{round(max(0, min(1, v)) * 255):02x}" for v in c)


def mix(a, b, k):
    return tuple(x + (y - x) * k for x, y in zip(a, b))


def contrast(a, b):
    def lum(c):
        r, g, b = (v / 12.92 if v <= 0.03928 else ((v + 0.055) / 1.055) ** 2.4 for v in c)
        return 0.2126 * r + 0.7152 * g + 0.0722 * b

    x, y = sorted((lum(a), lum(b)), reverse=True)
    return (x + 0.05) / (y + 0.05)


def palette(accent):
    acc = rgb(accent)
    h, _, s = colorsys.rgb_to_hls(*acc)
    hue = lambda sat, l: colorsys.hls_to_rgb(h, l, 0 if s < 0.08 else sat)
    white, solid = (1, 1, 1), hue(0.10, 0.09)
    over = lambda k: mix(solid, white, k)
    # Bright accents would wash out what is written on the chosen row.
    k = 0.30
    while contrast(mix(solid, acc, k), rgb("#f6f6f8")) < 8:
        k -= 0.01
    return {name: hx(v) for name, v in {
        "solid": solid, "deep": hue(0.20, 0.055), "text": rgb("#f6f6f8"), "file": over(0.80), "dim": over(0.66),
        "faint": over(0.48), "card": over(0.065), "track": over(0.12), "raised": over(0.17), "line": over(0.09),
        "accent": acc, "chosen": mix(solid, acc, k), "soft": mix(solid, acc, 0.16), "light": mix(acc, white, 0.45),
        "good": rgb("#4ade80"), "warn": rgb("#fbbf24"), "bad": rgb("#f87171"), "alarm": rgb("#fcb4b4"), "blue": rgb("#7aa2f7"),
    }.items()}


def theme(p):
    pair = lambda tag, bg, fg, inner="": f'<{tag} bg="{p.get(bg, bg)}" fg="{p.get(fg, fg)}">{inner}</{tag}>'
    kind = lambda tag, fg, sel="text": f'<{tag}>{pair("unselected", "none", fg)}{pair("selected", "chosen", sel)}</{tag}>'
    match = pair("unselected", "soft", "none") + pair("selected", "chosen", "none")
    files = (
        pair("unselected", "none", "file")
        + "<dirs>" + pair("unselected", "none", "text") + pair("selected", "chosen", "text")
        + kind("compressed", "blue") + kind("encrypted", "good") + kind("system", "faint") + kind("compatibility", "dim")
        + f"<match>{match}</match></dirs>"
        + pair("selected", "chosen", "text")
        + kind("compressed", "blue") + kind("encrypted", "good") + kind("system", "faint")
        + f'<match>{pair("frame", "none", "accent")}{match}</match>'
        + kind("favorites", "light") + kind("error", "bad", "alarm") + kind("compatibility", "dim")
        + pair("groupheader", "line", "light")
    )
    none = lambda *tags: "".join(pair(t, "none", "none") for t in tags)
    side = lambda tag, bar, text: f'<{tag}>{pair("active", bar, "solid")}{pair("inactive", bar, "solid")}{pair("text", text, text)}</{tag}>'
    leaves = f'<text>{pair("unselected", "none", "dim")}{pair("selected", "chosen", "text")}</text>'
    group = lambda tag, inner="": f'<{tag} frame="none" gradient_bottom="{p["track"]}" gradient_top="{p["track"]}" text="{p["text"]}">{inner}</{tag}>'
    glyphs = f'glyph="{p["faint"]}" glyph_hot="{p["accent"]}"'
    rel = " ".join(f'{k}_rel_{w}_{x}="{v}"' for k in ("file", "folder") for w, x, v in (("date", "back", "none"), ("date", "frame", "none"), ("size", "back", p["track"]), ("size", "frame", "none")))
    linked = " ".join(f'_{i}="{c}"' for i, c in enumerate(["#c084fc", "#38bdf8", "#4ade80", "#facc15", "#f472b6", "#fb923c", "#2dd4bf", "#ff5f57"], 1))
    colors = (
        f'<colors color_enable="0x20000800" color_enable_defaults="0x182400080021800" color_enable_values="0x80000020000800" color_flags="0x1800000000000" '
        f'syscol_groupcolumn="no" thumbnail_fill="{p["card"]}" thumbnail_folder1="{p["light"]}" thumbnail_folder2="{p["accent"]}" '
        f'thumbnail_folderline="{p["chosen"]}" thumbnail_foldertop="{p["light"]}" version="12" viewer_bg="{p["solid"]}" viewer_pic="{p["deep"]}">'
        f"<files>{files}</files>"
        + pair("background", "solid", "#000000", none("off", "dest") + pair("filtered", "solid", "none") + none("filtereddest"))
        + "<caption>" + side("source", "soft", "text") + side("dest", "card", "dim") + side("off", "card", "dim") + "</caption>"
        + pair("tree", "solid", "#000000", leaves + pair("dest", "solid", "#000000", leaves))
        + pair("statusbar", "solid", "dim")
        + "<graphs>" + pair("relative_size", "accent", "accent") + pair("relative_age", "faint", "faint") + "</graphs>"
        + pair("toolbar", "solid", "dim")
        + pair("tabs", "solid", "#000000", pair("unselected", "card", "dim") + pair("selected", "chosen", "text") + pair("hot", "raised", "text"))
        + "<metapane>" + pair("text", "none", "file") + pair("back", "card", "solid") + "</metapane>"
        + "<panelnc>" + pair("textandbg", "solid", "dim") + pair("borders", "line", "line") + pair("links", "faint", "accent") + "</panelnc>"
        + "<toolbars>" + pair("seps", "solid", "line") + "</toolbars>"
        + f'<lightbulb dest="{p["faint"]}" dual="{p["blue"]}" off="{p["track"]}" source="{p["accent"]}" />'
        + f"<rel_graph_extra {rel} />"
        + f'<free_space_graph back="{p["track"]}" bar_normal="{p["accent"]}" bar_warning="{p["bad"]}" enable="yes" frame="{p["line"]}" />'
        + f'<toolbar_extra menu_back="{p["card"]}" menu_frame_inner="{p["card"]}" menu_frame_outer="{p["raised"]}" path_field_bg="{p["card"]}" path_field_glyph="{p["dim"]}" selected="{p["raised"]}" toggled="{p["chosen"]}" />'
        + f"<folder_tree_extra {glyphs}><dest {glyphs} /></folder_tree_extra><group_header_extra {glyphs} />"
        + group("group_column", group("dest"))
        + f"<linked_tabs {linked} />"
        + f'<jobsbar back="{p["solid"]}" enable="yes" text="{p["dim"]}" />'
        + f'<fields fieldDefaults="1"><field bg="{p["card"]}" fg="none" id="sortfield" styles="0" /></fields>'
        + "</colors>"
    )
    face = lambda tag, px=13, weight=400, name="Segoe UI Variable Text": f"<{tag}>{name}/-{px},{weight},0,0,0,1,0,100,{round(px * 0.75)}</{tag}>"
    fonts = "".join(map(face, ("files", "tree", "status", "header", "thumbnails", "foldertabs", "panelnc", "jobsbar", "metapane", "infotips")))
    fonts += face("fdb", weight=600) + face("groups", 15, 600) + "".join(face(t, name="Consolas") for t in ("log", "renamemacro", "code"))
    icons = '<icons internalStyle="automatic"><set name="SHELLY" /><set name="default" /><set name="DOpus9" /></icons>'
    whole = f'<opus_theme author="SHELLY" colors="yes" fonts="yes" icons="yes" images="no" name="SHELLY" sounds="no"><fonts>{fonts}</fonts>{colors}{icons}</opus_theme>'
    root = ET.fromstring(whole)
    ET.indent(root, "\t")
    # Opus names these attributes with a digit, which XML does not allow and Opus reads all the same.
    text = ET.tostring(root, encoding="unicode", short_empty_elements=True)
    for i in range(1, 9):
        text = text.replace(f' _{i}="', f' {i}="')
    return '\ufeff<?xml version="1.0" encoding="UTF-8"?>\n' + text + "\n"


def preview(p):
    """A drawing of what it should look like, not a picture of Opus."""
    im = Image.new("RGB", (900, 520), p["solid"])
    d = ImageDraw.Draw(im)
    f = lambda n, bold=False: ImageFont.truetype("segoeuib.ttf" if bold else "segoeui.ttf", n)
    x = 14
    for t in ("File", "Edit", "Folder", "Settings"):
        d.text((x, 10), t, p["dim"], f(15))
        x += 74
    d.rounded_rectangle((230, 44, 886, 74), 8, p["card"])
    d.text((244, 49), "F:  ›  PALE VOX  ›  PROJECTS", p["text"], f(15))
    for i, (t, on) in enumerate((("PROJECTS", 1), ("RENDER", 0), ("SFX", 0))):
        d.rounded_rectangle((230 + i * 130, 84, 354 + i * 130, 112), 8, p["chosen" if on else "card"])
        d.text((246 + i * 130, 88), t, p["text" if on else "dim"], f(14))
    for i, t in enumerate(("Desktop", "Downloads", "PALE VOX", "    PROJECTS", "    RENDER", "Music")):
        if i == 3:
            d.rounded_rectangle((8, 84 + i * 32, 216, 112 + i * 32), 6, p["chosen"])
        d.text((22, 88 + i * 32), t, p["text" if i == 3 else "dim"], f(15))
    d.line((222, 84, 222, 480), p["line"])
    rows = [("CLIPS", "", "text", 0), ("SOURCE", "", "text", 0), ("episode.prproj", "18 MB", "file", 1), ("cover.png", "4 MB", "file", 0), ("archive.zip", "2 GB", "blue", 0), ("desktop.ini", "1 KB", "faint", 0)]
    d.text((246, 124), "Name", p["dim"], f(13))
    d.text((640, 124), "Size", p["dim"], f(13))
    for i, (n, s, c, on) in enumerate(rows):
        y = 150 + i * 34
        if on:
            d.rounded_rectangle((232, y, 884, y + 30), 6, p["chosen"])
        d.text((246, y + 5), n, p["text" if on else c], f(15, c == "text"))
        d.text((640, y + 5), s, p["text" if on else "dim"], f(15))
    d.line((0, 486, 900, 486), p["line"])
    d.text((14, 493), "1 / 6 files selected", p["dim"], f(14))
    d.rounded_rectangle((740, 499, 884, 507), 4, p["track"])
    d.rounded_rectangle((740, 499, 830, 507), 4, p["accent"])
    out = io.BytesIO()
    im.save(out, "JPEG", quality=94)
    return out.getvalue()


def main():
    p = palette(sys.argv[1] if len(sys.argv) > 1 else "#c084fc")
    out = Path(sys.argv[2]) if len(sys.argv) > 2 else Path(__file__).with_name("SHELLY.dlt")
    for text, back in (("text", "solid"), ("text", "chosen"), ("file", "solid"), ("dim", "solid"), ("dim", "card"), ("faint", "solid"), ("bad", "solid"), ("alarm", "chosen"), ("light", "line"), ("blue", "solid")):
        c = contrast(rgb(p[text]), rgb(p[back]))
        assert c >= 3.8, f"{text} on {back} is hard to read: {c:.1f}"
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
        z.writestr("theme.xml", theme(p).encode("utf-8"))
        z.writestr("preview.jpg", preview(p))
        dis = Path(__file__).with_name("SHELLY.dis")
        if dis.exists():
            z.write(dis, "Icons/SHELLY.dis")
    print(out, p)


if __name__ == "__main__":
    main()
