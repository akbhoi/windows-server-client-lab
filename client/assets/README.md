# Blank starting files

Lab Client gives a student these files when a practical or exam uses a blank Excel workbook or a
blank Access or Base database. Documents, slides and LibreOffice sheets start as an empty file,
which Office and LibreOffice open as a new document; Excel refuses an empty .xlsx, and a database
cannot be empty.

| File | What it is | How it was made |
|---|---|---|
| `blank.accdb` | An empty Access database, Access 2016 file format | [Jackcess](https://jackcess.sourceforge.io/) 4.0.8 (Apache License 2.0): `DatabaseBuilder.create(Database.FileFormat.V2016, file)`, which writes Jackcess's blank 2016 template |
| `blank.odb` | An empty LibreOffice Base database, embedded Firebird | LibreOffice 24.2 through UNO: a new `com.sun.star.sdb.DatabaseContext` data source with URL `sdbc:embedded:firebird`, saved with `storeAsURL`. LibreOffice creates the database inside the file when the first table is saved. The file was then opened again, connected once and saved, so it has the `database/` folder that LibreOffice adds on the first open; without it the very first open of each student's copy failed with "No storage or URL was given" |
| `blank.xlsx` | An empty Excel workbook with one sheet (Sheet) | openpyxl 3.1.5: `openpyxl.Workbook().save(...)`, with the author removed and the dates fixed to 2026-12-19. LibreOffice 24.2 opens it as an empty sheet |

None of them contains data. `client/src/lib.rs` (`blank_file`) embeds them with
`include_bytes!`; its tests check their first bytes.
