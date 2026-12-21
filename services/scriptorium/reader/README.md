# scriptorium-reader

## What it is
An EPUB opened on the device: its chapters as blocks, cut into screen-sized pages. No screen and no network; the caller says how wide text is. Of the book's stylesheets, bold, italic, size, alignment (justified too), indent, spacing and `display: none` are followed; fonts, colours and widths are not.

## Use cases
- `Epub::open`, `Epub::blocks`, then `paginate`; `position` and `page_at` turn a page into a place in the chapter and back.
