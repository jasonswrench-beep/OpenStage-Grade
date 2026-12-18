# Grade export profiles

Each JSON file here shapes the grade CSV for one learning management system. The app ships these four; an instructor can add more by
putting a profile file in a folder named `profiles` in the app's settings folder: `%APPDATA%\org.openstage.grade\profiles` on Windows,
`~/Library/Application Support/org.openstage.grade/profiles` on a Mac. No profile connects to anything: the app writes a file and
the instructor uploads it by hand.

Fields:

- `id`, `name`, `description`: how the profile is listed.
- `columnHint`: what to type as the assignment's column name for this system.
- `delimiter`: `","` or `"\t"`. `bom`: write a UTF-8 byte-order mark first (some systems need it to read accented names).
- `needs`: roster fields that must be filled in for a student's row to import (at least one of them). Students missing all of them are
  listed as a warning when exporting.
- `columns`: each output column's `header` and `value`. Both may use placeholders: `{name}`, `{sortName}`, `{firstName}`, `{lastName}`,
  `{sisId}`, `{email}`, `{username}`, `{lmsId}`, `{section}`, `{score}`, `{possible}`, `{percent}`, `{feedback}`, `{column}`.
  A value that has a placeholder but whose field is empty is written as an empty cell.
- `preRows`: rows written after the header and before the students (Canvas's "Points Possible" row).
- `endRow`: an optional last row.
