"""Makes SHELLY.dis, toolbar icons for Directory Opus from the font the shell takes its own from.

    python icons.py [#accent] [out.dis] [sheet.png]

The pictures are drawn from Segoe Fluent Icons of this Windows, so the result is for this
computer and is not part of the repository.
"""
import io
import sys
import zipfile
from pathlib import Path

from PIL import Image, ImageChops, ImageDraw, ImageFont

FONT = "SegoeIcons.ttf"
LINE = (0xE4, 0xE3, 0xE6)
COLS = 24
BIG = 8  # drawn this much larger, then made smaller

# name: glyph, or glyph and the small one in the corner; what starts with "=" is drawn below.
ADD, NO, PEN, OK, GO, DOWN, STAR, CLOCK, GEAR, LIST, SYNC, LOCK = "E710", "E711", "E70F", "E73E", "E72A", "E74B", "E735", "E823", "E713", "EA37", "E72C", "E72E"
MAP = """
copy E8C8|copyas E8C8 PEN|move E8DE|moveas E8DE PEN|duplicate E8C8 ADD|delete E74D|delete2 E74D|deletesecure E74D LOCK|deletepermanent E74D NO
rename E8AC|rename2 E8AC LIST|rename3 E8AC|rename4 E8AC|edit E70F|print E749|play E768|play2 E768|find E721|show E890|view E890|read E8A5|shortcut E71B
newlister E78B ADD|closelister E78B NO|window E78B|setsource =left|setdest =right|setoff =dual|swapsourcedest E8AB|dualdisplay =dual|dualhorizontal =rows|refresh E72C|exit E7E8
clipcopy E8C8|clipcut E8C6|clippaste E77F|clippasteshortcut E77F GO|undo E7A7|undo2 E7A7|redo2 E7A6|undolist E7A7 LIST|undodlg E81C
selectwild E762 STAR|selectall E8B3|selectnone E8E6|selectinvert E8B3 SYNC|reselect E8B3 CLOCK|advancedselect E762 GEAR|cyclemodes E8A9 SYNC
largeicons E8A9|smallicons E80A|listmode EA37|detailsmode E8FD|powermode E8FD STAR|thumbnails E8B9|thumbtails E8FD PIC|tile ECA5|filmstrip E8B2|checkboxmode E73A
foldertree =tree|foldertree2 =tree|goback E72B|goforward E72A|goup E74A|goroot EDA2|godesktop E7F4|golibraries E8F1|gomycomputer E7F8|gonetwork E968|gotrash E74D|gostartmenu E8A9|gostartfolder E80F|home E80F|gomydocuments E8A5
gocontrolpanel E713|favorites E734|favoritesadd E734 ADD|favoritesedit E734 PEN|favoriteslist E728|smartfavorites E735|smartfavoritesmenu E735 LIST|favoritesbar E728
recursivefilter E71C SYNC|filterfolder E8B7 FUN|filterfield E71C|deletefilter E71C NO|clearfilters E71C NO|recentlist E81C|recentlistclear E81C NO|recentmenu E81C
prefs E713|importlist E8B5|importload E8B5|loadprefs E8B5 GEAR|saveprefs E74E GEAR|editprefs E713 PEN|importexport E8AB|customize E70F GEAR
opentoolbar =bar OPENB|newtoolbar =bar ADD|resettoolbars =bar SYNC|savetoolbarstate =bar OK|toolbarlist =bar|closetoolbar =bar NO|deftoolbar =bar STAR|defaultmenu =bar
togglesounds E767|help E897|contents E8FD|search E721|index E8D2|manual E82D|keyboardmap E765|about E946|licencemanager EB95|cli E756|cliadmin E756 SHIELD
pathfield =path|viewerpane =pane|viewerpane2 =pane|metapane =low|outputwindow =low|findpane =low|syncpane1 E895|syncpane E895|dupepane E8C8|statusbar =status|formatlock E8FD LOCK|navlock E72E|listerproperties E78B GEAR
newcommand E756 ADD|newmenu E700 ADD|newbuttonmenu E700 ADD|format E8FD GEAR|folderformatslist E8FD GEAR|currentformattype E8FD|join =join|split =split|set E713
otherplugins EA86|viewerplugins EA86|vfsplugins EA86|stylelist E8A9|styles E790|themes E790|darklightmode E793
ftp E774|ftpconnect E774|ftpbinary E774|ftpascii E774|ftpauto E774|ftpsiteproperties E774 GEAR|downloads E896|ftpsitelist E774 LIST|ftpaddsite E774 ADD|ftpaddressbook E774 STAR|ftpaddressmenu E774 LIST|ftplog E774 LIST
email E715|mailfile E715|zipandmail F012 MAILB|contactslist E77B|setdefaultlister E78B STAR|changedefprinter E749 OK|drivebuttons EDA2|drivebuttons2 EDA2|mapnetworkdrive E8CE|disconnectnetworkdrive E8CD|networkdrive E8CE|marker E7C1
newzipfile F012 ADD|addtozip F012|extract F012 UPB|ziptoolkit F012 GEAR|viewpanelayout =pane|layoutlist E8A9 LIST|savesinglelister E74E|savealllisters E74E ADD|layoutload E838|savedlayoutsedit E8A9 PEN
makedir E8F4|getsizes E9D9|folderproperties E8B7 INFO|printfolder E749|folderoptions E8B7 GEAR|setcolor E790|readonly E72E|setcomment E90A|setdate E787|updateexisting E895 OK|updateall E895
properties E946|setattr E8EC|setattr2 E8EC|filetype E7C3 GEAR|filetype2 E7C3|usercommand E77B|flatviewgrouped =flat|flatviewmixed =flat2|flatviewmixednofolders =flat3|flatviewoff =flat NO|flatview =flat
foldertabs =tabs|newtab =tabs ADD|closetab =tabs NO|duplicatetab =tabs COPYB|undoclosetab =tabs CLOCK|foldertabgrouplist =tabs LIST
addtocollection E8F1 ADD|removecollection E8F1 NO|newcollection E8F1 ADD|deletecollection E8F1 NO|gocollection E8F1|collections E8F1|newlibrary E8F1 ADD
imageconversion E8B9 SYNC|rotateleft ~E7AD|rotateright E7AD|thumbnailsize E8B9 GEAR|imageshack E8B9 UPB|flickrsync E8B9 SYNC|flickrsync2 E8B9 SYNC|adminmode EA18|compatibilityfiles E7C3 SHIELD|fullrowselection =row
filecommands E7C3 LIST|file E7C3|misc E712|user E77B|setwallpaper E771|copyfilenames E8C8 LIST|editmeta E8EC PEN|gridlines =grid|sortby E8CB|groupby F168|logs E9F9|filelog E9F9|scriptlog E9F9|crashlogs EBE8
newfile E7C3 ADD|newtextfile E8A5 ADD|goupnewlister E74A ADD|goupnewtab E74A ADD|searchfield E721|showhidden E890|showsystem E890 GEAR|slideshow E786|checkforupdates E777|newquery E721 ADD
folder E8B7|paper E7C3|bugs EBE8|8ball E9CE|smiley E76E|script E943|installscript E943 ADD|password E72E|office E8A5
exchangemarkedpicture E8AB|markpicture E7C1|showmarkedpictures E7C1 LIST|findpresets E721 STAR|folderexpanded E838|folderexpander E76C|listerlink E71B|viewerlink E71B
monitornext E7F4 GO|monitorprev E7F4 BACKB|recycleconfirm E74D OK|recycleenable E74D SYNC|releasenotes E8A5|screenshot E722|sort_alpha E8CB|sort_date E787|sort_shooting E722|status E7C1|weblinks E774
viewerfullscreen E740|viewernext E72A|viewerprev E72B|viewerrotateleft ~E7AD|viewerrotateright E7AD|viewerzoomfit E9A6|viewerzoomgrow E740|viewerzoomin E8A3|viewerzoomorig E71E|viewerzoomout E71F
"""
SMALL = dict(ADD=ADD, NO=NO, PEN=PEN, OK=OK, GO=GO, DOWN=DOWN, STAR=STAR, CLOCK=CLOCK, GEAR=GEAR, LIST=LIST, SYNC=SYNC, LOCK=LOCK,
             PIC="E8B9", FUN="E71C", OPENB="E838", SHIELD="EA18", MAILB="E715", UPB="E74A", INFO="E946", COPYB="E8C8", BACKB="E72B")


def names():
    out = {}
    for item in MAP.replace("\n", "|").split("|"):
        if item.strip():
            name, *how = item.split()
            assert name not in out, name
            out[name] = how
    return out


def glyph(code, n, share):
    """One glyph as a mask, centred by what is drawn and not by its cell."""
    flip = code.startswith("~")
    f = ImageFont.truetype(FONT, round(n * share))
    ch = chr(int(code.lstrip("~"), 16))
    assert f.getmask(ch).getbbox(), f"no glyph {code}"
    im = Image.new("L", (n, n))
    ImageDraw.Draw(im).text((n / 2, n / 2), ch, 255, f, anchor="mm")
    x0, y0, x1, y1 = im.getbbox()
    im = ImageChops.offset(im, round((n - x0 - x1) / 2), round((n - y0 - y1) / 2))
    return im.transpose(Image.FLIP_LEFT_RIGHT) if flip else im


def shape(kind, n):
    """What the font has no picture of: panes, tabs and trees. Two masks, the second in the accent."""
    a, b = Image.new("L", (n, n)), Image.new("L", (n, n))
    da, db = ImageDraw.Draw(a), ImageDraw.Draw(b)
    u, w = n / 20, max(1, round(n / 20 * 1.25))
    box = lambda d, x0, y0, x1, y1, r=2, fill=None: d.rounded_rectangle((x0 * u, y0 * u, x1 * u, y1 * u), r * u, fill, None if fill else 255, w)
    line = lambda d, x0, y0, x1, y1: d.line((x0 * u, y0 * u, x1 * u, y1 * u), 255, w)
    if kind in ("dual", "left", "right", "rows", "pane", "low", "status", "bar", "path", "grid", "row"):
        box(da, 2, 3.5, 18, 16.5)
    if kind in ("dual", "left", "right"):
        line(da, 10, 3.5, 10, 16.5)
    if kind in ("dual", "right"):
        box(db, 11.6, 5.4, 16.2, 14.6, 1, 255)
    if kind == "left":
        box(db, 3.8, 5.4, 8.4, 14.6, 1, 255)
    if kind == "rows":
        line(da, 2, 10, 18, 10)
        box(db, 3.8, 11.5, 16.2, 14.8, 1, 255)
    if kind == "pane":
        box(db, 11.2, 5.4, 16.2, 14.6, 1, 255)
    if kind == "low":
        box(db, 3.8, 10.8, 16.2, 14.7, 1, 255)
    if kind == "status":
        box(db, 3.8, 12.7, 16.2, 14.8, 0.8, 255)
    if kind == "bar":
        box(db, 3.8, 5.3, 16.2, 8.2, 0.8, 255)
    if kind == "row":
        box(db, 3.8, 8.4, 16.2, 11.6, 0.8, 255)
    if kind == "path":
        a, b = Image.new("L", (n, n)), b
        da = ImageDraw.Draw(a)
        box(da, 1.5, 6, 18.5, 14, 2.5)
        db.line([(5 * u, 8 * u), (7 * u, 10 * u), (5 * u, 12 * u)], 255, w, "curve")
    if kind == "grid":
        for t in (7.8, 12.2):
            line(da, 2, t, 18, t)
        line(db, 10, 4.2, 10, 15.8)
    if kind == "tabs":
        box(da, 2, 7, 18, 16.5)
        box(db, 2.6, 3.4, 9, 6.2, 1, 255)
        box(da, 10.4, 3.4, 16.8, 6.2, 1)
    if kind == "tree":
        box(da, 2, 2.5, 8.5, 6.5, 1.2)
        line(da, 4.5, 6.5, 4.5, 15.8)
        line(da, 4.5, 10.2, 9, 10.2)
        line(da, 4.5, 15.8, 9, 15.8)
        for y in (8.2, 13.8):
            box(db, 10, y, 18, y + 4, 1.2, 255)
    if kind.startswith("flat"):
        k = kind[4:]
        for i, y in enumerate((3.6, 7.9, 12.2, 16.4)):
            x = 6.5 if (i % 2 and not k) else 2
            d = db if (i % 2 == 0 and k != "3") else da
            line(d, x, y, 18, y)
    if kind in ("join", "split"):
        box(da, 1.8, 4, 7, 16, 1.2)
        box(da, 13, 4, 18.2, 16, 1.2)
        if kind == "join":
            line(db, 8.4, 10, 11.6, 10)
            line(db, 10, 8.4, 10, 11.6)
        else:
            line(db, 10, 3, 10, 17)
    return a, b


def icon(how, size, accent):
    n = size * BIG
    out = Image.new("RGBA", (n, n))
    if how[0].startswith("="):
        a, b = shape(how[0][1:], n)
    else:
        a, b = glyph(how[0], n, 0.86), Image.new("L", (n, n))
    if len(how) > 1:
        # The small one sits in a hole of its own, or the two run into each other.
        m = round(n * 0.52)
        spot = (n - m, n - m)
        hole = Image.new("L", (n, n), 255)
        ImageDraw.Draw(hole).ellipse((spot[0], spot[1], n + m * 0.12, n + m * 0.12), 0)
        a, b = ImageChops.multiply(a, hole), ImageChops.multiply(b, hole)
        f = ImageFont.truetype(FONT, round(m * 0.9))
        ImageDraw.Draw(b).text((spot[0] + m / 2, spot[1] + m / 2), chr(int(SMALL[how[1]], 16)), 255, f, anchor="mm", stroke_width=max(1, n // 90), stroke_fill=255)
    for mask, col in ((a, LINE), (b, accent)):
        layer = Image.new("RGBA", (n, n), (*col, 0))
        layer.putalpha(mask)
        out = Image.alpha_composite(out, layer)
    return out.resize((size, size), Image.BOX)


def sheet(all_, size, accent):
    rows = -(-(len(all_) + 2) // COLS)
    im = Image.new("RGBA", (COLS * size, rows * size))
    for i, how in enumerate(all_.values(), 2):  # the first two stay empty
        im.paste(icon(how, size, accent), (i % COLS * size, i // COLS * size))
    return im


def main():
    accent = sys.argv[1] if len(sys.argv) > 1 else "#c084fc"
    out = Path(sys.argv[2]) if len(sys.argv) > 2 else Path(__file__).with_name("SHELLY.dis")
    col = tuple(int(accent[i : i + 2], 16) for i in (1, 3, 5))
    all_ = names()
    xml = ['<?xml version="1.0" encoding="UTF-8"?>', '<iconset name="SHELLY">', "\t<display_name>SHELLY</display_name>", "\t<copyright></copyright>", "\t<artist>SHELLY</artist>"]
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
        for kind, size in (("small", 22), ("large", 32)):
            data = io.BytesIO()
            sheet(all_, size, col).save(data, "PNG")
            z.writestr(f"SHELLY-{kind}.png", data.getvalue())
            xml.append(f'\t<set filename="SHELLY-{kind}.png" height="{size}" size="{kind}" width="{size}">')
            for i, name in enumerate(["empty", "spacer", *all_]):
                xml.append(f'\t\t<icon col="{i % COLS + 1}" name="{name}" row="{i // COLS + 1}" />')
            xml.append("\t</set>")
        z.writestr("SHELLY.xml", "\n".join([*xml, "</iconset>", ""]))
    if len(sys.argv) > 3:
        w, h, per = 108, 66, 14
        im = Image.new("RGB", (w * per, h * -(-len(all_) // per)), "#171519")
        d, f = ImageDraw.Draw(im), ImageFont.truetype("segoeui.ttf", 11)
        for i, (name, how) in enumerate(all_.items()):
            x, y = i % per * w, i // per * h
            for size, at in ((22, 14), (32, 52)):
                p = icon(how, size, col)
                im.paste(p, (x + at, y + 24 - size // 2), p)
            d.text((x + w / 2, y + 54), name[:18], "#a09fa2", f, anchor="mm")
        im.save(sys.argv[3])
    print(len(all_), "icons", out)


if __name__ == "__main__":
    main()
