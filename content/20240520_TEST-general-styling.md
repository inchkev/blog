---
title: "[TEST] General styling"
description: Description
date: 2024-05-20
draft: true
---

A markdown tour de force to help me style my blog

## This is an h2

Text text text text text **bold text bold text bold text** text text... _italic text italic text italic text_... text text! Text text, ~~strikethrough text strikethrough text~~ **strong **with strong** in it** *emph *with emph* in it*

### This is an h3,

Text text text text text,

#### This is an h4,

| Month    | Website hosting          |
| -------- | ------------------------ |
| January  | $1,000                   |
| February | $800<br><br>newline test |
| March    | $1,250                   |

Help guys how do i budget this?

##### This is an h5 (markdown tables support text alignment????)

| Item              | In Stock | Price |
| :---------------- | :------: | ----: |
| Python Hat        |   True   | 23.99 |
| SQL Hat           |   True   | 23.99 |
| Codecademy Tee    |  False   | 19.99 |
| Codecademy Hoodie |  False   | 42.99 |

Courtesy of https://www.codecademy.com/resources/docs/markdown/tables

###### And this is an h6, the smallest heading possible.

## Lists

I'll want to make lists. Unordered ones. Lists are nice because sometimes you don't want to write fully-formed, coherent, sentences, but would much rather:

- record quick ideas,
- group similar ones,
- or use it to imply associations between items.
- lists can be nested too.
  - they can keep going...
    - and going...
      - and going!
- _that's enough._
  > blockquote in the middle
- how rude to interrupt the unordered list

---

Don't forget ordered lists! For example, here is what I ate on May 18th, 2024, ordered chronologically.

1. Greek yogurt, maple syrup, Eleven Madison Park granola
2. El pastor super burrito from El Castillito
3. One bite of Chia's pasta alla vodka
4. Half a bbq pork pineapple bun from Pineapple King Bakery
5. _Small_ glass of merlot
6. Hot toddy with lemon syrup instead of lemon since we ran out

   1. You can also have indented lists.

      indented element

   2. (not a food, sorry)

      ```python
      print('hello, world!')
      ```

   3. test

## Creature comforts

According to the [markdown guide] you can add a title for a link. My favorite cooking website is [Serious Eats](https://www.seriouseats.com/ "Serious Eats is the destination for delicious food, with definitive recipes, trailblazing science, and essential guides to eating and knowing all about the ...") (try hovering over the "Serious Eats" link)

I'm using a crate[^1] that supports github flavored markdown too, so in theory checkboxes should work too! Let's see:

- [ ] Cyan
- [ ] Magenta
- [x] Yellow
  - [x] Daffodil
- [ ] Key

Github flavored markdown also supports footnotes[^2]

---

## Code

My favorite thing to do in rust has got to be the `let-else` block. Something I don't quite understand yet is the difference between `and_then()` and `map()`. [`std::path::Path`](https://doc.rust-lang.org/std/path/struct.Path.html) is awesome

Here's a code block, formatted in rust,

```rust
fn copy_media_and_update_source<P: AsRef<Path>>(html: &str, move_dir: P) -> String {
    let document = kuchikiki::parse_html().one(html);

    for img_tag in document.select("img").unwrap() {
        let img_src = {
            let attributes = img_tag.attributes.borrow();
            attributes.get("src").unwrap_or_default().to_owned()
        };

        let img_path = CONTENT_DIR.join(&img_src);
        let img_dest = move_dir.as_ref().join(&img_src);

        fs::copy(img_path, img_dest).unwrap();

        let mut attributes_mut = img_tag.attributes.borrow_mut();
        if let Ok(img_dims) = get_image_dims(CONTENT_DIR.join(&img_src)) {
            attributes_mut.insert("width", img_dims.width.to_string());
            attributes_mut.insert("height", img_dims.height.to_string());
        }
    }
    document.to_string()
}
```

and in javascript,

```javascript
/**
 * Calculates the relative luminance L as defined by WVAG 2.0.
 *
 * See https://www.w3.org/TR/WCAG20/#relativeluminancedef
 *
 * @param {number} R8bit
 * @param {number} G8bit
 * @param {number} B8bit
 * @returns {number}
 */
function calculateRelativeLuminance(R8bit, G8bit, B8bit) {
  const RsRGB = R8bit / 255;
  const GsRGB = G8bit / 255;
  const BsRGB = B8bit / 255;
  const R =
    RsRGB <= 0.03928 ? RsRGB / 12.92 : Math.pow((RsRGB + 0.055) / 1.055, 2.4);
  const G =
    GsRGB <= 0.03928 ? GsRGB / 12.92 : Math.pow((GsRGB + 0.055) / 1.055, 2.4);
  const B =
    BsRGB <= 0.03928 ? BsRGB / 12.92 : Math.pow((BsRGB + 0.055) / 1.055, 2.4);
  return 0.2126 * R + 0.7152 * G + 0.0722 * B;
}
```

and in python.

```python
@property
def modelview_matrix(self) -> mat4:
    """Returns a mat4 representing the current modelview matrix."""
    mat = glm.lookAt(vec3(0.0, -self._dist * 2.0 / self._zoom, 0.0),  # eye
                     vec3(0.0, 0.0, 0.0),                             # center
                     vec3(0.0, 0.0, 1.0))                             # up
    return glm.translate(mat * glm.mat4_cast(self._rot_quat), self._center)
```

json,

```json
{
  "firstName": "Kevin",
  "lastName": "Chen",
  "age": 22
}
```

plaintext,

```plaintext
plaintext
```

## Extras

From https://www.markdownguide.org/hacks/#link-targets

- Copyright (©) — &copy;
- Registered trademark (®) — &reg;
- Trademark (™) — &trade;
- Euro (€) — &euro;
- Left arrow (←) — &larr;
- Up arrow (↑) — &uarr;
- Right arrow (→) — &rarr;
- Down arrow (↓) — &darr;
- Degree (°) — &#176;
- Pi (π) — &#960;

<aside class="searched-words">
  markdown aside
</aside>

> Multiline quote
>
> Multiline quote, **line 2**
>
> `Line 3`
>
> > blockquotes can be nested

[markdown guide]: https://www.markdownguide.org/basic-syntax/

[^1]: https://github.com/wooorm/markdown-rs
[^2]: https://github.blog/changelog/2021-09-30-footnotes-now-supported-in-markdown-fields/
