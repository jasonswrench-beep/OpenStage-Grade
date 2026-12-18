# Changes

## Unreleased

- The feedback paragraph no longer doubles its stops when a level's description ends in one ("format.;" and "way.." are gone).
- PDF grading forms carry the date on this computer's clock, not the UTC date, so a form made in the evening is not dated tomorrow.
- Quick grade shows the same cloud-sync warning as New course and Open course when its folder is in OneDrive, iCloud and the like.
- Close course waits for anything still being saved.
- The grammar check leaves sources in an annotated bibliography alone (they have no References heading above them), never spells
  links and DOIs, and no longer takes "This annotated bibliography" for a vague "This".
- The student lists when papers are added or moved follow the roster's order (last names), not first names.
- Importing a grading workbook on Windows names the rubric after the file, not after the whole path.
- Alt shortcuts (Alt+1 to 4, Alt+T, K, J, L) read the key itself, so Option works for them on a Mac.
- The Writing patterns hint names the Comment library page as the tab does.
- The style check's finding for an italic comma after a journal title no longer suggests comment APA-135, which is about title case
  and italics in general. The finding still shows, with no comment, until one fits.
- README: "Note to the student" in place of "Additional comments"; the profiles README says where the profiles folder is.

## 0.3.0

- Hide names, on the grading page: a code in place of each student's name, and names covered where they are found on the papers,
  in page headers too. Show names brings them back, after asking. An author cited with the same surname stays readable. Select
  any name that was missed and choose Hide this. Names in pictures are not found, so check each paper yourself. The files, and
  the feedback you return, are not changed. Names in the boxes you type in are covered on the screen too, but a screen reader still reads
  what the box holds. Assignments that used blind grading now cover names on the papers as well.
- Save copies without names, on the assignment page for the whole class or on the grading page for one paper: a new PDF of each
  paper with names blacked out where they are found, named by the student's code. The names are gone from the file, not only
  covered, and comments, scores and hidden details are not in it. A list afterwards says what to look at on each copy. Some names
  may be missed, so look over every copy before you share it. Scans are left out, since their words cannot be read.
- A paper from a student who is not on the roster: when you add papers, choose New student beside it. The name comes from the file and you
  can change it, and the student is added to the roster.
- Ready to return, on the assignment page above Export: lists students whose grading has begun and has something unfinished. It looks for rows
  with no score, papers with no comments, style comments added with the whole class on papers not opened since, and a classmate's name in the
  comments or note. Each has a button that opens the student. Nothing stops you from returning the work. Nicknames and misspelled names are
  missed. Courses are updated to a new format (15) as they open, which version 0.2.0 cannot read.
- Save graded PDFs, on the assignment page: the graded PDF of every paper at once, each named for its student. Papers not fully scored
  are left out unless you include them, and a list afterwards says which ones to look at. Scans are included on their own pages, here
  and for one paper.
- Fixed: two students with the same name got the same file name for their PDF grading forms, so one replaced the other. Their student
  IDs, or a number, are now added.
- Bold and italic in comments: Ctrl+B and Ctrl+I, or the B and I buttons, in rubric comments, comments on the paper, the note to the
  student and the comment library. They show as you type and carry into the graded PDF, the PDF forms and the comments in annotated Word
  copies. Words pasted from Word or a web page keep their bold and italic and nothing else. Grade files for a learning management system
  take plain words only, so they leave the formatting out. Comments written before are unchanged.
- Security: a course folder made by someone else could make Grade write or delete files outside that folder, when its lock was removed or a
  paper or student was deleted. Every path and file name in a course is now checked, and a course whose own folders are links to other
  places is not opened. Versions 0.1.0 to 0.2.0 have this problem, so in those versions open only courses from people you trust.
- Security: links to outside files are taken out of the copy of a paper that Word is given to show its pages, so a paper cannot make Word
  contact another computer. A linked picture that is not stored in the paper does not show. A paper with a web page or other document kept
  whole inside it shows its words instead of its pages. The student's own file is not changed.
- Locking a course names any readable paper it could not remove because another program had it open, and removes it when the course is next
  opened. The course is not backed up until then.
- Security: PDF.js, which shows papers, is updated to 6.2.108. The version before it could let a harmful PDF run a script in programs that
  use PDF scripting (CVE-2026-16633). Grade never turned that on, and its window blocks scripts from outside the app. Version 0.2.0 did not
  include PDF.js.
- Security: two old copies of the zip library, asked for by the grammar checker and by a part that is listed but never built, are replaced by
  the fixed version 9 that Grade already reads Word files with. Grade did not open any file with the old copies.
- Security: the part that stores courses is updated to SQLite 3.54.1. In the version before it, a course file prepared by someone else could
  make SQLite read leftover pieces of the program's own memory (CVE-2026-119375). Grade also now refuses anything written into a course
  file that tries to use more of SQLite than a course needs. Courses open as before, and nothing in them changes.
- Security: the part that reads the text in Word and Excel files (quick-xml) is updated to 0.42. A file made for the purpose could keep the
  version before it busy for minutes or hours (RUSTSEC-2026-0194). A second fault fixed with it (RUSTSEC-2026-0195) was in a part Grade does
  not use. Papers, comments and grade files read the same as before.
- Fixed: a style, citation, grammar or writing pattern check that finished after you left the grading page put its message over a newer
  one on the page you had moved to. A check now says nothing once its page is closed.
- Back up this course, on the Assignments page: a dated copy of the whole course, student files included, in a folder you pick. The copy
  is checked as it is made and opens like any course, named as a backup. A locked course's backup is locked too, and you are warned when
  the folder is synced to a cloud service. Backups are yours to look after: purging or locking a course does not change them.
- Before a new version updates a course, a copy of its project file is kept in the course folder, under before-update. Only the newest
  is kept, and it is removed when you lock or purge the course, change its passphrase or delete a student.
- Fixed: PDFs saved from Google Docs or Chrome lost spaces between words ("Adams et al." read as "Adamset al."), so the style check
  said references were missing when they were there. Comments already on those papers stay on their words.
- Fixed: on PDFs, a title page in small type was read last and reported missing, and a wrapped line or page range that opened with a
  number was reported as a sentence starting with a numeral. Page ranges broken after their dash are read whole.
- Fixed: a title page followed straight by the references, and a citation such as (Krane and Robin (2020)), are now recognized.
- Fixed: names starting with letters such as "Ł" or "Ø" were sorted after "Z", so the style check called them out of order. They now
  sort with L and O, in every style, and match a citation typed with the plain letter.
- Style comments for the whole class, on the assignment page: checks every paper, lists the comments by kind with how many papers
  each would go on, and puts the ones you choose on the papers together. Papers already fully scored are left out unless you say
  otherwise. The batch can be taken back while the app stays open; comments you changed since are left alone.
- Comments kept with an assignment: add, order, edit and import them on the assignment page, each beside a rubric row or level
  if you like. They come first when you grade that assignment, and are put in only when you choose them. "Save for this
  assignment" under a comment box keeps one while you grade.
- Copy assignments from another course, with their settings, rubric and comments. Students, papers, scores and feedback are
  never copied. Comments can also be copied on their own, and ones already there are skipped.
- An assignment can follow its style in part: choose which of references, citations, page layout, title page, and numbers and
  dashes the style check looks at. The choice also applies to the comments added to annotated Word copies.
- Annotated bibliographies: the style check tells the sources from the student's notes on them, in a plain list or a template,
  and says how many sources it found.
- The style, citation, grammar and writing pattern checks read PDFs. Layout is not checked in a PDF, and a scan has no words
  to read.
- Papers show on their own pages, exactly as they were handed in, with fonts, spacing, margins and pictures, and comments and
  edits go right on them. For a Word paper, the copy of Word on your computer makes the pages; the student's file is not changed
  and nothing leaves the computer. Without Word, or in a course locked with a passphrase, a Word paper shows its words and says
  its layout is not exact. Words only shows the words alone, for larger text.
- Comments and edits go on PDF and text papers too, as bubbles beside the words. The bar above a paper says how
  many there are and moves between them, and rubric comments and the note show above the paper.
- Put all the style check's comments on a paper at once, each beside its passage, then change or delete the ones you disagree with.
- Save graded PDF, on the grading page: the paper's own pages with its comments and edits, the rubric and the note in one PDF.
- Local AI assist is removed. A model small enough to run on most computers did not suggest levels reliably. Scores and comments
  already saved stay as they are. If you downloaded the model in 0.2.0, the app no longer uses the 2.7 GB file: you can delete
  the `models` folder in the app's own data folder (on Windows, `%LOCALAPPDATA%\org.openstage.grade`).
- Rubric import reads points that sit in a row of their own, and levels listed from lowest to highest.
- Saving a comment that seems to name a student on the roster asks first.
- Courses opened in this version are updated and no longer open in 0.2.0. To copy from a course last used in an earlier
  version, open it once in this one first.

## 0.2.0

### Grading

- Quick grade, bulk upload of papers with a way to fix a mismatched name, rubric import (Word, Excel, PDF) and rubric reuse.
- Comments and tracked edits right on a Word paper, in Word-style bubbles, kept in a Word copy of the paper.
- Each assignment has its own style: APA 7 (student or professional paper), MLA 9, Chicago 18 or Turabian 10, each in
  notes-and-bibliography or author-date form, or none.

### Comments

- A built-in comment catalog of 710 comments in seven subjects (Grammar, Argument, APA Style, MLA Style, Chicago Style,
  Turabian and General), with subject and section menus. The former starter comments are the General subject.
- Style comments name the manual section, so students can look the rule up.
- A chosen comment says where it went; dialog errors show in the dialog.

### Checks

- Style check for APA 7, MLA 9, Chicago 18 and Turabian 10: paper format, citations, notes, and the reference list,
  Works Cited or bibliography. Every finding names its manual section and offers a matching comment. Tuned on sample and
  synthetic papers to keep false alarms down.
- Grammar check with suggestions to accept or dismiss, and checks of the course's own. Spelling suggestions offer the edit
  only.
- Writing patterns: advice on writing habits often associated with AI. It is not an AI detector and gives no score. A
  course can add its own patterns and switch the built-in nine off.

## 0.1.1

- The Mac app is now signed with a Developer ID certificate and notarised by Apple, so it opens normally the first time,
  with no right-click needed. Nothing in the app itself changed.
- The Windows installer is still not code-signed; SmartScreen behaves as described under 0.1.0.

## 0.1.0 (first release)

The first public version. Everything in the OpenStage Grade Specification, Phases 1 to 3.

### Grading

- Courses as folders, saved on every change; student originals are copied in and never edited.
- Rubric builder with criteria, lettered sub-rows, levels, scores and optional weights. Scores are kept exactly, to a
  thousandth of a point.
- Roster import from CSV or gradebook exports; student work (.docx, .pdf, .txt, .md, images, audio and video) matched to
  students by file name.
- Keyboard-first grading screen: the work fills the window, and the rubric, comments, APA 7 review and AI assist open on the
  right. Number keys pick levels; Ctrl+K searches comments; Alt+Up and Alt+Down move between rubric rows; Alt+Left and
  Alt+Right move between students.
- Comment library: inserted exactly as stored, shortcut codes, tags, usage counts, near-duplicate flags, version history, and
  import and export as CSV, Excel or Word.
- Blind grading, dual (strict and liberal) scoring, feedback paragraphs, and grading workbook import.
- APA 7 review of style and citations, offered as suggestions.
- Audio and video work with timed comments (Alt+T).
- Answer-sheet scores from OpenAssess into one rubric row.

### Exports

- Tagged (accessible) PDF grading forms, one per student or combined for the class.
- Grade files for Canvas, D2L Brightspace, Blackboard and Moodle.
- Class summary as CSV or tagged PDF.
- Annotated Word copies with rubric feedback as comments and APA 7 fixes as tracked changes.

### Privacy and safety

- No network use in grading, no telemetry. The only network use is the optional AI model download, started from Settings.
- Course lock: encryption at rest (AES-256-GCM, Argon2id) for every piece of student data and every student file.
- Purge removes all student data from a course.
- Optional local AI assist (Qwen3.5 4B, run on the computer by llama.cpp): level suggestions and feedback drafts, applied
  only when you click them.

### Known limits

- The Windows installer and the Mac app are not code-signed. Windows SmartScreen shows "Windows protected your PC" on first
  run (choose More info, then Run anyway); on a Mac, right-click the app and choose Open the first time.
- Course files (`course.osgrade`) do not yet open by double-click; open them from the app.
- The Mac build is compiled and tested on GitHub's Mac machines but has not been tried by hand.
