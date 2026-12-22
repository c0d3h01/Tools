#!/usr/bin/env python3
"""Writes tests/data/outline.pdf: five pages and an outline that uses every
way of naming a destination, plus a loop and a dangling reference.

Development tool; `cargo test` reads only the file it writes. With
`--check`, prints the outline poppler reads (pdftohtml -xml), which the
expected tree in tests/outline.rs was compared with.

Outline (title: target):
  Chapter 1: page 1 via explicit /Dest [p /XYZ 0 700 null], open, bold, red
    Section 1.1: page 2 via a name in the catalog /Dests
    Section 1.2: page 3 via a string in the /Names /Dests tree (kids with
                 /Limits), through a dictionary with /D
  Chapter 2: page 4 via a /GoTo action with /D [p /Fit], closed, italic
    Section 2.1: page 5 via a /GoTo action naming a tree string
      Deep: page 2, explicit, /FitH 500
  Website: /URI action
  Lost: a destination naming a page object that does not exist
  (its /Next points back at Chapter 1: a loop)
"""
import os
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "..", "data", "outline.pdf")


def main():
    objs = {}
    page_nums = [10, 11, 12, 13, 14]
    objs[1] = "<< /Type /Catalog /Pages 2 0 R /Outlines 3 0 R /Dests 30 0 R /Names << /Dests 31 0 R >> >>"
    objs[2] = "<< /Type /Pages /Kids [%s] /Count 5 /MediaBox [0 0 200 200] >>" % " ".join("%d 0 R" % n for n in page_nums)
    for i, n in enumerate(page_nums):
        objs[n] = "<< /Type /Page /Parent 2 0 R /Contents %d 0 R >>" % (n + 10)
        body = "BT /F1 24 Tf 20 100 Td (Page %d) Tj ET" % (i + 1)
        objs[n + 10] = "<< /Length %d >>\nstream\n%s\nendstream" % (len(body), body)
        objs[n] = objs[n].replace(">>", "/Resources << /Font << /F1 40 0 R >> >> >>", 1)
    objs[40] = "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>"
    # Outline items 3 (root), 4..
    objs[3] = "<< /Type /Outlines /First 4 0 R /Last 9 0 R /Count 5 >>"
    objs[4] = ("<< /Title (Chapter 1) /Parent 3 0 R /Next 7 0 R /First 5 0 R /Last 6 0 R /Count 2 "
               "/Dest [10 0 R /XYZ 0 700 null] /C [1 0 0] /F 2 >>")
    objs[5] = "<< /Title (Section 1.1) /Parent 4 0 R /Next 6 0 R /Dest /sec11 >>"
    objs[6] = "<< /Title <FEFF00530065006300740069006F006E00200031002E0032002000E9> /Parent 4 0 R /Prev 5 0 R /Dest (sec12) >>"
    objs[7] = ("<< /Title (Chapter 2) /Parent 3 0 R /Prev 4 0 R /Next 9 0 R /First 8 0 R /Last 8 0 R /Count -2 "
               "/A << /S /GoTo /D [13 0 R /Fit] >> /F 1 >>")
    objs[8] = "<< /Title (Section 2.1) /Parent 7 0 R /First 20 0 R /Last 20 0 R /Count 1 /A << /S /GoTo /D (sec21) >> >>"
    objs[20] = "<< /Title (Deep) /Parent 8 0 R /Dest [11 0 R /FitH 500] >>"
    objs[9] = ("<< /Title (Website) /Parent 3 0 R /Prev 7 0 R /Next 21 0 R "
               "/A << /S /URI /URI (https://example.com/docs) >> >>")
    objs[21] = "<< /Title (Lost) /Parent 3 0 R /Prev 9 0 R /Next 4 0 R /Dest [99 0 R /Fit] >>"
    # Named destinations.
    objs[30] = "<< /sec11 [11 0 R /XYZ null null null] >>"
    objs[31] = "<< /Kids [32 0 R 33 0 R] >>"
    objs[32] = "<< /Limits [(aaa) (sec12)] /Names [(aaa) [10 0 R /Fit] (sec12) 34 0 R] >>"
    objs[33] = "<< /Limits [(sec2) (zzz)] /Names [(sec21) [14 0 R /XYZ 10 20 2]] >>"
    objs[34] = "<< /D [12 0 R /FitB] >>"

    out = bytearray(b"%PDF-1.7\n%\xe2\xe3\xcf\xd3\n")
    offsets = {}
    for n in sorted(objs):
        offsets[n] = len(out)
        out += b"%d 0 obj\n%s\nendobj\n" % (n, objs[n].encode("latin-1"))
    size = max(objs) + 1
    xref = len(out)
    out += b"xref\n0 %d\n" % size
    for n in range(size):
        out += (b"%010d 00000 n\r\n" % offsets[n]) if n in offsets else b"0000000000 65535 f\r\n"
    out += b"trailer\n<< /Size %d /Root 1 0 R >>\nstartxref\n%d\n%%%%EOF\n" % (size, xref)
    with open(OUT, "wb") as f:
        f.write(out)
    print(OUT, len(out))
    if "--check" in sys.argv:
        r = subprocess.run(["pdftohtml", "-xml", "-i", "-stdout", "-q", OUT], capture_output=True, text=True)
        print("\n".join(l for l in r.stdout.splitlines() if "outline" in l or "item" in l))


if __name__ == "__main__":
    main()
