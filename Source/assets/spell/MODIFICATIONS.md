# Hunspell in MatterFlow

Derived from [Hunspell 1.7.3](https://github.com/hunspell/hunspell/tree/v1.7.3/src/hunspell) by initial developer Németh László and contributors, based on MySpell by Kevin Hendricks. The bundled Hunspell code and its modifications are distributed under [MPL 1.1](COPYING.MPL).

On 2026-12-18 MatterFlow contributor @bebmah adapted FileMgr in `hunspell/filemgr.cxx` and `hunspell/filemgr.hxx` to read dictionary data from an in-memory stream supplied by the application instead of a file in the working directory. All other bundled upstream sources are unchanged. The source of this version is available in [the v0.2.0 tree](https://github.com/Bedmah/MatterFlow/tree/v0.2.0/Source/assets/spell), including in the release source archives.

The dictionaries are unmodified. See [Russian terms](README_ru_RU.txt), [English terms](README_en_US.txt) and [frequency table attribution, changes and terms](FREQUENCY.txt). The filtered tables remain available under CC BY-SA 4.0.
