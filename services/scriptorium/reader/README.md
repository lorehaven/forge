# scriptorium-reader

## What it is
An EPUB opened on the device: its chapters as blocks, cut into screen-sized pages. No screen and no network; the caller says how wide text is. The book's own styles are not followed: bold, italic, headings, quotes, lists and pictures are kept.

## Use cases
- `Epub::open`, `Epub::blocks`, then `paginate`; `position` and `page_at` turn a page into a place in the chapter and back.
