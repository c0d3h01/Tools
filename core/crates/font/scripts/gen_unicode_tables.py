#!/usr/bin/env python3
"""Generates src/shape/unicode_tables.rs, the Unicode data the shaper needs.

Run from crates/font:

    python3 scripts/gen_unicode_tables.py > src/shape/unicode_tables.rs

Sources: Python's unicodedata (general category, combining class,
decompositions, composition through NFC) and Perl's Unicode::UCD (script,
joining type and group, Indic syllabic and positional categories, bidi
mirroring glyph, default-ignorable code points). Both ship with the system;
nothing is downloaded.
"""

import json
import subprocess
import sys
import unicodedata

MAX_CP = 0x10FFFF

PERL = r'''
use Unicode::UCD qw(prop_invmap prop_invlist prop_value_aliases);
use JSON::PP;
my %out;
for my $p ("Script", "Joining_Type", "Joining_Group", "Indic_Syllabic_Category",
           "Indic_Positional_Category", "Bidi_Mirroring_Glyph") {
    my ($l, $m, $f, $d) = prop_invmap($p);
    $out{$p} = [$l, [map { ref($_) ? "" : "$_" } @$m]];
}
my %short;
my ($l, $m) = prop_invmap("Script");
for my $name (@$m) { my @a = prop_value_aliases("Script", $name); $short{$name} = $a[0]; }
$out{"script_short"} = \%short;
$out{"Default_Ignorable_Code_Point"} = [prop_invlist("Default_Ignorable_Code_Point")];
print JSON::PP->new->canonical->encode(\%out);
'''


def perl_data():
    out = subprocess.run(["perl", "-e", PERL], check=True, capture_output=True, text=True).stdout
    return json.loads(out)


def invmap_lookup(invmap):
    """Expands a Perl inversion map into a function cp -> value."""
    starts, values = invmap
    import bisect

    def f(cp):
        i = bisect.bisect_right(starts, cp) - 1
        return values[i]

    return f


def ranges_of(fn, lo=0, hi=MAX_CP):
    """Inversion map [(start, value)] of fn over lo..=hi."""
    out = []
    prev = object()
    for cp in range(lo, hi + 1):
        v = fn(cp)
        if v != prev:
            out.append((cp, v))
            prev = v
    return out


GC_ORDER = ["Cc", "Cf", "Cn", "Co", "Cs", "Ll", "Lm", "Lo", "Lt", "Lu", "Mc", "Me", "Mn", "Nd", "Nl", "No",
            "Pc", "Pd", "Pe", "Pf", "Pi", "Po", "Ps", "Sc", "Sk", "Sm", "So", "Zl", "Zp", "Zs"]

# Combining classes rearranged so that marks sort in the order fonts are
# built for: Hebrew points in their traditional order, Arabic shadda before
# the vowel signs, Thai/Lao/Tibetan vowel signs before tone marks, and the
# Telugu length marks treated as spacing.
MODIFIED_CCC = {
    10: 22, 11: 15, 12: 16, 13: 17, 14: 23, 15: 18, 16: 19, 17: 20, 18: 21, 19: 14, 20: 24, 21: 12,
    22: 25, 23: 13, 24: 10, 25: 11, 26: 26,
    27: 28, 28: 29, 29: 30, 30: 31, 31: 32, 32: 33, 33: 27, 34: 34, 35: 35,
    36: 36, 84: 0, 91: 0, 103: 3, 107: 107, 118: 118, 122: 122, 129: 129, 130: 132, 132: 131,
}


def modified_ccc(cp):
    if cp == 0x1A60 or cp == 0x0FC6:
        return 254
    if cp == 0x0F39:
        return 127
    c = unicodedata.combining(chr(cp))
    return MODIFIED_CCC.get(c, c)


# Code points whose decompositions are included: below U+3000 (Latin,
# Greek, Cyrillic, Arabic, Indic and the rest of the alphabetic scripts) and
# the Hebrew presentation forms.
def decomp_in_scope(cp):
    return cp < 0x3000 or 0xFB1D <= cp <= 0xFB4F


def canonical_decomposition(cp):
    d = unicodedata.decomposition(chr(cp))
    if not d or d.startswith("<"):
        return None
    parts = [int(x, 16) for x in d.split()]
    if len(parts) == 1:
        return (parts[0], 0)
    if len(parts) == 2:
        return (parts[0], parts[1])
    raise ValueError(hex(cp))


# Joining types the shaper uses. C (join causing) is folded into D.
JT_CODE = {"U": 0, "L": 1, "R": 2, "D": 3, "C": 3, "T": 6}
JG_ALAPH = 4
JG_DALATH_RISH = 5

# Indic syllabic category -> shaper category (see src/shape/indic.rs).
INSC = {
    "Other": "X", "Avagraha": "Symbol", "Bindu": "SM", "Brahmi_Joining_Number": "PLACEHOLDER",
    "Cantillation_Mark": "A", "Consonant": "C", "Consonant_Dead": "C", "Consonant_Final": "CM",
    "Consonant_Head_Letter": "C", "Consonant_Initial_Postfixed": "C", "Consonant_Killer": "M",
    "Consonant_Medial": "CM", "Consonant_Placeholder": "PLACEHOLDER", "Consonant_Preceding_Repha": "Repha",
    "Consonant_Prefixed": "X", "Consonant_Subjoined": "CM", "Consonant_Succeeding_Repha": "CM",
    "Consonant_With_Stacker": "CS", "Gemination_Mark": "SM", "Invisible_Stacker": "H", "Joiner": "ZWJ",
    "Modifying_Letter": "X", "Non_Joiner": "ZWNJ", "Nukta": "N", "Number": "PLACEHOLDER",
    "Number_Joiner": "PLACEHOLDER", "Pure_Killer": "M", "Register_Shifter": "RS", "Syllable_Modifier": "SM",
    "Tone_Letter": "X", "Tone_Mark": "N", "Virama": "H", "Visarga": "SM", "Vowel": "V",
    "Vowel_Dependent": "M", "Vowel_Independent": "V",
}
CATS = ["X", "C", "V", "N", "H", "ZWNJ", "ZWJ", "M", "SM", "A", "PLACEHOLDER", "DOTTEDCIRCLE", "RS",
        "Repha", "Ra", "CM", "Symbol", "CS"]
# Positions, in reordering order (see src/shape/indic.rs).
POSITIONS = ["START", "RA_TO_BECOME_REPH", "PRE_M", "PRE_C", "BASE_C", "AFTER_MAIN", "ABOVE_C",
             "BEFORE_SUB", "BELOW_C", "AFTER_SUB", "BEFORE_POST", "POST_C", "AFTER_POST", "SMVD", "END"]

INDIC_RANGES = [(0x0900, 0x097F), (0xA8E0, 0xA8FF), (0x1CD0, 0x1CFF)]
INDIC_EXTRA = [0x00A0, 0x200C, 0x200D, 0x2010, 0x2011, 0x2012, 0x2013, 0x2014, 0x2015, 0x2022, 0x25CC,
               0x25FB, 0x25FC, 0x25FD, 0x25FE, 0x00D7]


def indic_props(cp, insc, inpc):
    cat = INSC.get(insc(cp), "X")
    if cp == 0x25CC:
        cat = "DOTTEDCIRCLE"
    elif cp in (0x00A0, 0x00D7, 0x2010, 0x2011, 0x2012, 0x2013, 0x2014, 0x2015, 0x2022, 0x25FB, 0x25FC,
                0x25FD, 0x25FE):
        cat = "PLACEHOLDER"
    elif cp == 0x200C:
        cat = "ZWNJ"
    elif cp == 0x200D:
        cat = "ZWJ"
    elif cp == 0x0930:
        cat = "Ra"
    elif cp in (0x0953, 0x0954):
        # These act like bindus.
        cat = "SM"
    elif cp in (0x1CF5, 0x1CF6):
        # These act like consonants.
        cat = "C"
    elif 0x1CE2 <= cp <= 0x1CE8 or cp == 0x1CED:
        # Treated like tone marks.
        cat = "A"
    elif 0xA8F2 <= cp <= 0xA8F7 or 0x1CE9 <= cp <= 0x1CEC or 0x1CEE <= cp <= 0x1CF1:
        # These take marks in standalone clusters, like the avagraha.
        cat = "Symbol"
    pc = inpc(cp)
    if cat in ("C", "CS", "Ra", "CM", "V", "PLACEHOLDER", "DOTTEDCIRCLE"):
        pos = "BASE_C"
    elif cat == "M":
        # Devanagari: a left matra is pre-base; every other matra comes after
        # the subjoined forms.
        pos = "PRE_M" if pc in ("Left",) else "AFTER_SUB"
    elif cat in ("SM", "A", "Symbol"):
        pos = "SMVD"
    else:
        # Reordering gives the remaining marks the position of what they follow.
        pos = "END"
    return CATS.index(cat), POSITIONS.index(pos)


# OpenType script tags for ISO 15924 codes that are not simply lower-cased.
OT_TAG = {"Hira": "kana", "Kana": "kana", "Laoo": "lao ", "Yiii": "yi  ", "Nkoo": "nko ", "Vaii": "vai ",
          "Zyyy": "DFLT", "Zinh": "DFLT", "Zzzz": "DFLT"}


def pack(ranges):
    return [(start << 8) | v for start, v in ranges]


def emit_u32_array(name, values, doc):
    print(f"/// {doc}")
    print(f"pub(crate) static {name}: &[u32] = &[")
    line = "   "
    for v in values:
        s = f" 0x{v:08x},"
        if len(line) + len(s) > 120:
            print(line)
            line = "   "
        line += s
    print(line)
    print("];")
    print()


def emit_u16_triples(name, triples, doc):
    print(f"/// {doc}")
    print(f"pub(crate) static {name}: &[[u16; 3]] = &[")
    line = "   "
    for t in triples:
        s = " [0x%04x, 0x%04x, 0x%04x]," % t
        if len(line) + len(s) > 120:
            print(line)
            line = "   "
        line += s
    print(line)
    print("];")
    print()


def main():
    pd = perl_data()
    script = invmap_lookup(pd["Script"])
    jt = invmap_lookup(pd["Joining_Type"])
    jg = invmap_lookup(pd["Joining_Group"])
    insc = invmap_lookup(pd["Indic_Syllabic_Category"])
    inpc = invmap_lookup(pd["Indic_Positional_Category"])
    mirror = invmap_lookup(pd["Bidi_Mirroring_Glyph"])
    short = pd["script_short"]

    print("// Generated by scripts/gen_unicode_tables.py from the Unicode Character")
    print(f"// Database (Python unicodedata {unicodedata.unidata_version}, Perl Unicode::UCD). Do not edit.")
    print("//")
    print("// Inversion maps are packed as (first code point << 8) | value; a value")
    print("// holds from its code point up to the next entry's.")
    print()
    print("#![allow(clippy::unreadable_literal)]")
    print()

    # General category.
    gc = ranges_of(lambda cp: GC_ORDER.index(unicodedata.category(chr(cp))))
    emit_u32_array("GENERAL_CATEGORY", pack(gc), "General category as an index into `GeneralCategory`.")

    # Modified combining class.
    ccc = ranges_of(modified_ccc)
    emit_u32_array("COMBINING_CLASS", pack(ccc), "Canonical combining class, rearranged for shaping.")

    # Scripts: names in order of first appearance, Unknown/Common/Inherited first.
    names = ["Unknown", "Common", "Inherited"]
    for n in pd["Script"][1]:
        if n not in names:
            names.append(n)
    sc = ranges_of(lambda cp: names.index(script(cp)))
    emit_u32_array("SCRIPT", pack(sc), "Script as an index into `SCRIPT_TAGS`.")
    print("/// ISO 15924 code and OpenType tag of each script in `SCRIPT`.")
    print("pub(crate) static SCRIPT_TAGS: &[(&[u8; 4], &[u8; 4])] = &[")
    for n in names:
        iso = short[n]
        ot = OT_TAG.get(iso, iso.lower())
        print(f"    (b\"{iso}\", b\"{ot}\"),")
    print("];")
    print()

    # Joining type: explicit values only; marks and format characters that
    # are not listed are transparent, the rest non-joining (decided in code).
    def joining(cp):
        t = jt(cp)
        g = jg(cp)
        if g == "Alaph":
            return JG_ALAPH
        if g == "Dalath_Rish":
            return JG_DALATH_RISH
        code = JT_CODE[t]
        mark_or_format = unicodedata.category(chr(cp)) in ("Mn", "Me", "Cf")
        # Leave out what the default gives: T for marks and format
        # characters, U for everything else.
        if (code == 6 and mark_or_format) or (code == 0 and not mark_or_format):
            return 7
        return code

    jranges = ranges_of(joining)
    emit_u32_array("JOINING_TYPE", pack(jranges),
                   "Joining type: 0 U, 1 L, 2 R, 3 D (and C), 4 Alaph, 5 Dalath-Rish, 6 T, 7 the "
                   "default (T for marks and format characters, U otherwise).")

    # Indic categories for Devanagari and the characters syllables use.
    entries = []
    cps = sorted(set([cp for lo, hi in INDIC_RANGES for cp in range(lo, hi + 1)] + INDIC_EXTRA))
    for cp in cps:
        c, p = indic_props(cp, insc, inpc)
        entries.append((cp, c, p))
    print("/// Indic category and position: (code point, category, position).")
    print("pub(crate) static INDIC: &[(u32, u8, u8)] = &[")
    line = "   "
    for e in entries:
        s = " (0x%04x, %d, %d)," % e
        if len(line) + len(s) > 120:
            print(line)
            line = "   "
        line += s
    print(line)
    print("];")
    print()

    # Mirroring pairs.
    starts, values = pd["Bidi_Mirroring_Glyph"]
    pairs = []
    for i, s in enumerate(starts):
        if values[i] == "":
            continue
        end = starts[i + 1] if i + 1 < len(starts) else MAX_CP + 1
        for cp in range(s, end):
            m = mirror(cp)
            if m != "":
                pairs.append((cp, int(m)))
    assert all(a < 0x10000 and b < 0x10000 for a, b in pairs)
    print("/// Bidi mirroring glyph pairs, sorted by the first code point.")
    print("pub(crate) static MIRRORING: &[[u16; 2]] = &[")
    line = "   "
    for a, b in pairs:
        s = " [0x%04x, 0x%04x]," % (a, b)
        if len(line) + len(s) > 120:
            print(line)
            line = "   "
        line += s
    print(line)
    print("];")
    print()

    # Default ignorables: an inversion list.
    di = pd["Default_Ignorable_Code_Point"]
    print("/// Default-ignorable code points: inversion list (even entries start a range,")
    print("/// odd entries end it, exclusive).")
    print("pub(crate) static DEFAULT_IGNORABLE: &[u32] = &[" + ", ".join("0x%x" % int(v) for v in di) + "];")
    print()

    # Decompositions and compositions.
    dec = []
    for cp in range(0, 0x10000):
        if not decomp_in_scope(cp):
            continue
        d = canonical_decomposition(cp)
        if d is None:
            continue
        a, b = d
        if a >= 0x10000 or b >= 0x10000:
            continue
        dec.append((cp, a, b))
    emit_u16_triples("DECOMPOSITION", dec, "Canonical decompositions (code point, first, second or 0), sorted.")
    comp = []
    for cp, a, b in dec:
        if b == 0:
            continue
        if unicodedata.normalize("NFC", chr(a) + chr(b)) == chr(cp):
            comp.append((a, b, cp))
    comp.sort()
    emit_u16_triples("COMPOSITION", comp, "Canonical compositions (first, second, composed), sorted.")


if __name__ == "__main__":
    sys.exit(main())
