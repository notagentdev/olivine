# Third-party notices

What other projects give to the program of Olivine beyond the code of its Rust crates, with the notice each one
asks for. A package of the app carries this file: `packaging/macos/bundle.sh` puts it into `Contents/Resources/`
of the bundle.

Not in this file: the licence texts of the Rust crates in `Cargo.lock`. A package that goes to other people must
add them; no such package is made today (`packaging/README.md`). The icons of the app (Codicons, CC BY 4.0) have
their licence text in `crates/olivin-ui/assets/icons/`.

## STIX Two Math and the dvips colour names (typeset math)

The crate [`latex-rust`](https://crates.io/crates/latex-rust) 2.1.1 (MIT OR Apache-2.0) typesets the formulas of
a note. Its code holds the font STIX Two Math, version 2.13 (`fonts/stix-two-math/STIXTwoMath-Regular.otf`, SIL
Open Font License 1.1) and a table of the dvips colour names (`data/dvipsnames.tsv`, LaTeX Project Public License
1.3c), so both are in the program. Olivine changes neither of them.

The notice of the crate, unchanged (`NOTICE`):

```text
LaTeX-Rust
Copyright 2026 Jeffrey S Carr

Licensed under MIT OR Apache-2.0.

This product embeds STIX Two Math (version 2.13), licensed under the
SIL Open Font License 1.1. See fonts/stix-two-math/OFL.txt.

STIX Fonts is a trademark of The Institute of Electrical and
Electronics Engineers, Inc.

This product includes a modified copy of the dvips color names
(dvipsnam.def), taken from the `%<*dvipsnames>` section of drivers.dtx
in the LaTeX graphics bundle.

Copyright 1994 David Carlisle and Sebastian Rahtz
Copyright 1995-1999 David Carlisle
Copyright 2000-2026 The LaTeX Project

That material is licensed under the LaTeX Project Public License,
version 1.3c or any later version. The latest version of the license
is at https://www.latex-project.org/lppl.txt and version 1.3c or later
is part of all distributions of LaTeX version 2008 or later.

data/dvipsnames.tsv is the modified file. It is clearly marked as
changed in its own header: the definitions were rewritten as a
tab-separated table and the rows were re-sorted alphabetically by
name. Upstream dvipsnam.def keeps the dvips color-wheel order. The
CMYK numbers, including TealBlue (0.86, 0, 0.34, 0.02), match
drivers.dtx. The file is named dvipsnames.tsv so it is not a drop-in
replacement for dvipsnam.def under LaTeX. The original authors and
The LaTeX Project do not maintain or support this file.

A complete unmodified copy of the graphics bundle, including
drivers.dtx, is available from
https://github.com/latex3/latex2e/tree/develop/required/graphics
(CTAN: macros/latex/required/graphics).

The MIT and Apache-2.0 terms apply to the Rust source. They do not
relicense data/dvipsnames.tsv or the STIX font. Anyone who distributes
the color table must keep the header in data/dvipsnames.tsv and this
notice, so the file stays identified as a modified work and a recipient
can still obtain the original graphics bundle.
```

The licence of the font, unchanged (`fonts/stix-two-math/OFL.txt`):

```text
Copyright 2001-2021 The STIX Fonts Project Authors (https://github.com/stipub/stixfonts)

STIX Fonts™ is a trademark of The Institute of Electrical and
Electronics Engineers, Inc.

Portions copyright © 1998–2003 by MicroPress, Inc.
(www.micropress-inc.com), with Reserved Font Name TM Math.
To obtain additional mathematical fonts, please contact
    MicroPress, Inc.,
    68-30 Harrow Street,
    Forest Hills, NY 11375,
    USA
    Phone: (718) 575-1816.  

Portions copyright © 1990 by Elsevier, Inc.  

Portions copyright © 2010, 2012, 2014 Adobe Systems Incorporated.

This Font Software is licensed under the SIL Open Font License, Version 1.1.
This license is copied below, and is also available with a FAQ at:
http://scripts.sil.org/OFL

-----------------------------------------------------------
SIL OPEN FONT LICENSE Version 1.1 - 26 February 2007
-----------------------------------------------------------

PREAMBLE
The goals of the Open Font License (OFL) are to stimulate worldwide
development of collaborative font projects, to support the font creation
efforts of academic and linguistic communities, and to provide a free and
open framework in which fonts may be shared and improved in partnership
with others.

The OFL allows the licensed fonts to be used, studied, modified and
redistributed freely as long as they are not sold by themselves. The
fonts, including any derivative works, can be bundled, embedded, 
redistributed and/or sold with any software provided that any reserved
names are not used by derivative works. The fonts and derivatives,
however, cannot be released under any other type of license. The
requirement for fonts to remain under this license does not apply
to any document created using the fonts or their derivatives.

DEFINITIONS
"Font Software" refers to the set of files released by the Copyright
Holder(s) under this license and clearly marked as such. This may
include source files, build scripts and documentation.

"Reserved Font Name" refers to any names specified as such after the
copyright statement(s).

"Original Version" refers to the collection of Font Software components as
distributed by the Copyright Holder(s).

"Modified Version" refers to any derivative made by adding to, deleting,
or substituting -- in part or in whole -- any of the components of the
Original Version, by changing formats or by porting the Font Software to a
new environment.

"Author" refers to any designer, engineer, programmer, technical
writer or other person who contributed to the Font Software.

PERMISSION & CONDITIONS
Permission is hereby granted, free of charge, to any person obtaining
a copy of the Font Software, to use, study, copy, merge, embed, modify,
redistribute, and sell modified and unmodified copies of the Font
Software, subject to the following conditions:

1) Neither the Font Software nor any of its individual components,
in Original or Modified Versions, may be sold by itself.

2) Original or Modified Versions of the Font Software may be bundled,
redistributed and/or sold with any software, provided that each copy
contains the above copyright notice and this license. These can be
included either as stand-alone text files, human-readable headers or
in the appropriate machine-readable metadata fields within text or
binary files as long as those fields can be easily viewed by the user.

3) No Modified Version of the Font Software may use the Reserved Font
Name(s) unless explicit written permission is granted by the corresponding
Copyright Holder. This restriction only applies to the primary font name as
presented to the users.

4) The name(s) of the Copyright Holder(s) or the Author(s) of the Font
Software shall not be used to promote, endorse or advertise any
Modified Version, except to acknowledge the contribution(s) of the
Copyright Holder(s) and the Author(s) or with their explicit written
permission.

5) The Font Software, modified or unmodified, in part or in whole,
must be distributed entirely under this license, and must not be
distributed under any other license. The requirement for fonts to
remain under this license does not apply to any document created
using the Font Software.

TERMINATION
This license becomes null and void if any of the above conditions are
not met.

DISCLAIMER
THE FONT SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND,
EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO ANY WARRANTIES OF
MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT
OF COPYRIGHT, PATENT, TRADEMARK, OR OTHER RIGHT. IN NO EVENT SHALL THE
COPYRIGHT HOLDER BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY,
INCLUDING ANY GENERAL, SPECIAL, INDIRECT, INCIDENTAL, OR CONSEQUENTIAL
DAMAGES, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING
FROM, OUT OF THE USE OR INABILITY TO USE THE FONT SOFTWARE OR FROM
OTHER DEALINGS IN THE FONT SOFTWARE.
```

## Syntax definitions (the colours of code blocks)

The crate [`syntect`](https://crates.io/crates/syntect) 5.3.0 (MIT) gives code blocks their colours. Olivine
builds it with the feature `default-syntaxes`, so the syntax definitions that syntect ships are in the program;
its themes are not. syntect makes these definitions from its folder `testdata/Packages` (`src/dumps.rs`), which
is the repository <https://github.com/sublimehq/Packages> (`.gitmodules` of syntect).

The licence of syntect, unchanged (`LICENSE.txt`):

```text
MIT License

Copyright (c) 2017 Tristan Hume, Keith Hall, Google Inc and other contributors

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

The licence file of the Sublime Text packages, unchanged (`LICENSE`, read on 2026-12-09):

```text
If not otherwise specified (see below), files in this repository fall under the following license:

    Permission to copy, use, modify, sell and distribute this
    software is granted. This software is provided "as is" without
    express or implied warranty, and with no claim as to its
    suitability for any purpose.

An exception is made for files in readable text which contain their own license information, or files where an accompanying file exists (in the same directory) with a “-license” suffix added to the base-name name of the original file, and an extension of txt, html, or similar. For example “tidy” is accompanied by “tidy-license.txt”.
```

Not checked: which files of that repository have a licence of their own, and which commit of it syntect 5.3.0
took. A package that goes to other people needs that list.

## mermaid-rs-renderer (diagrams)

The crate [`mermaid-rs-renderer`](https://crates.io/crates/mermaid-rs-renderer) 0.3.1 (MIT) draws Mermaid
diagrams. It has no font of its own. Its licence, unchanged (`LICENSE`):

```text
MIT License

Copyright (c) 2026 mermaid-rs-renderer contributors

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```
