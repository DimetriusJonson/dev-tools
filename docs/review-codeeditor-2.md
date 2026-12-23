# Review: коммиты после `9e7d3cb` до `cc04f6f`

Проверенные коммиты (редактор и смежные изменения диапазона):

- `91ccbfd` — fix(code-editor): resolve review findings for the native editor
- `1475af6` — fix(code-editor): keep folds correct across markers, edits and IME
- `5528a0a` — code editor (P2): hard plain-mode limit for read-only documents
- `036be0e` — code editor: cache lexer states per line with lazy invalidation
- `e0efbf0` — code-editor: relayout the overlay on container resize (stage 5, P1)
- `27920a5` — code-editor: paint only the scrolled window of rows (stage 5, P4)
- `00134ba` — code-editor: index the painted window by view rows, not plan entries
- `45ef01c` — code-editor: cache the fold plan and follow a moved row height (stage 5, P4)
- `1d22dcc` — code-editor: keep the caret's document position across a fold toggle
- `4f55863` — code-editor: paint the fold end line's tail on the marker row
- `caedd8c` — code-editor: scroll the search match into view on navigation
- `ef18303` — code-editor: match the search shortcut by physical key, not character
- `2643c32` — code-editor: keep syntax highlighting on the Share page
- `e381fb8` — code-editor: test the search lifecycle, hidden-match navigation and plain-mode limits
- `849fe65` — Add line-wrap toggle to code editors
- Вне редактора: `771a6a8`, `8ab061e`, `8544686` (release v0.7.0), `d28f51d`, `f2874e8`, `cc04f6f` и docs-коммиты (`803bda4`, `95225ff`, `980453d`, `dade1ea`, `e5c447a`) — просмотрены, замечаний нет.

Код не изменялся; создан только этот отчёт. На HEAD `cargo test -p app --lib` проходит (140 тестов, 0 падений); CI теперь запускает и этот набор (`.github/workflows/ci.yml`).

Исправления из этого отчёта выполнены в рабочей копии (ниже, раздел «Исправления»); после них `cargo test -p app --lib` — 152 теста, 0 падений.

---

## Критические баги

### 1. Cut через строку маркера молча откатывает документ, а буфер обмена получает скрытые строки

**Коммиты:** `1475af6`, `91ccbfd` (путь отказа правки), вместе с существующим `on_cut`
**Файлы:** `app/src/components/ui/code_editor/component.rs` (`on_cut` :364–395, `commit` :130–176), `fold.rs` (`remove_view_range` :559–567, `expand` :258–293)

Сценарий:

1. XML со свёрнутым fold-ом, view: `"\u{E000}\nrest"` (маркер — одна UTF-16-символьная строка, скрытые строки `<a>`, `x`, `</a>` в view отсутствуют).
2. Пользователь выделяет диапазон, пересекающий строку маркера (любое выделение через fold: от `rest` вверх через маркер, или всё выделение) и нажимает Ctrl+X.
3. `on_cut`: `fold::selection_text` кладёт в буфер исходный текст fold-а (скрытые строки), `prevent_default`, затем `fold::remove_view_range` splice-ит **view**-текст: символ маркера удаляется, но скрытые строки удалять не из чего — их в view нет.
4. Dispatch `input` → `commit`: `fold::expand` считает маркеры в view (0 или сокращённое число) и сравнивает с числом свёрнутых fold-ов (`expand` :264–267) — не сходится → `None` → правка **отклоняется**, модель не меняется, textarea перерисовывается из модели.
5. Итог: буфер обмена получил текст fold-а, документ **не изменён**, view откатился. Cut выглядит успешным; последующая вставка дублирует содержимое, которое supposedly удалено.

Тот же путь для вставки/Backspace, ломающих маркерную строку, но там откат без записи в буфер — менее вреден.

**Что нужно исправить:** `on_cut` не должен splice-ить view. Нужно отображать смещения выделения view-координат в документные (строка маркера → все строки fold-а, по плану view), splice-ить **документный** текст и проводить его через `set_text` — тогда `commit`读到ет корректный документ. Альтернатива минимум: до dispatch `input` проверять, не задевает ли удаление маркерную строку, и в этом случае редактировать документ через fold-план, а не view.

**Тесты:** нет теста round-trip cut→expand при свёрнутом fold-е. `remove_view_range` (:1515) и `selection_text` (:1442–1513) покрыты по отдельности, но их комбинация (выделение через маркер → splice → `expand` → `None`) не покрыта — именно этот тест нашёл бы баг. Нужен host-тест в `fold.rs`: собрать view со свёрнутым fold-ом, взять диапазон через маркер, `remove_view_range`, `expand` — assert `None`/документ не изменён.

---

### 2. Отклонённая правка выбрасывает каретку в конец документа

**Коммит:** `91ccbfd`, `1475af6` (путь отказа в `commit`)
**Файл:** `app/src/components/ui/code_editor/component.rs` (`commit` :154–166)

При `expand → None` правка отклоняется: `set_text` — no-op (модель не менялась), затем textarea перерисовывается через `textarea.set_value(&projected)` (:164). Браузер при программной установке `value` перемещает каретку в конец нового значения и сбрасывает выделение; позиция скролла может зажиматься. В отличие от `toggle_fold` (controller.rs :783–794), который явно сохраняет и восстанавливает выделение, путь отказа ничего не восстанавливает.

Сценарии: ввод символа в строку маркера; Backspace в начале строки после маркера (склейка маркера с соседней); cut с перекрытием маркера (баг #1). После отката view каретка оказывается в конце документа — следующее нажатие ключа редактирует не то место, где работал пользователь. Откат выглядит как «самолёт»: текст вернулся, но фокус потерян.

**Что нужно исправить:** в пути отказа запомнить `selection_start`/`selection_end` до `set_value` и восстановить после, зажимая в длину projected-view — тот же паттерн, что в `toggle_fold` (controller.rs :783–794).

**Тесты:** `component.rs` не имеет ни одного теста (0 `#[test]`), путь отказа достижим только через DOM. Минимум — вынести чистую часть (отображение документной позиции каретки в позицию projected-view с зажимом) и покрыть host-тестом по образцу тестов `remap_selection` (fold.rs :1379–1440).

---

## Прочие замечания

### 3. (потенциальный, низкий) Асимметрия guard-ов wrap-эффектов и ранний возврат `set_wrap`

**Коммит:** `849fe65`
**Файлы:** `component.rs` (:94–118), `controller.rs` (`set_wrap` :698–716)

`Effect::new`, следящий за root (:98–102), защищён `if root_ref.get().is_some()`; `Effect::watch` (:107–114) вызывает `controller.set_wrap` **без** проверки root. `set_wrap` при `state.wrap == wrap` делает ранний возврат (:701) до установки класса `ce-wrap` и перерисовки. Если watch когда-либо сработает при root None (комментарий :90–93 предполагает, что первый прогон эффектов бывает «до mount»), `state.wrap` «застревает» без класса, а последующий перепрогон `Effect::new` получает ранний возврат → класс не навешен, перерисовки нет до следующего переключения.

Сейчас баг не проявляется: tachys проставляет `node_ref` при подключении элемента (`NodeRefContainer::load`), что происходит до прогона спланированных эффектов. Но асимметрия хрупка (зависит от планирования эффектов leptos). Исправление: guard-ить watch по root так же, как `Effect::new`, либо делать ранний возврат в `set_wrap` устойчивым (проверять класс на DOM, а не только state).

### Производительность (не баги; зафиксировано в плане stage 5, §7)

- `paint_window` (controller.rs :350) вызывает `measure_line_h()` на каждое scroll-событие — принудитель синхронного layout на тик скролла. Длинные документы: кэшировать высоту строки и инвалидировать её при resize/перерисовке/смене темы.
- `add_match_marks_in` (highlights.rs :161) — O(matches × строк окна) на перерисовку: каждое совпадение сканирует строки окна в поиске своей строки. При тысячах совпадений стоимость растёт квадратично; возможен предварительный индекс «строка → совпадения».

---

## Проверено и признано корректным

- `invalidate_line_states`: ранний стоп и усечение кэша состояний лексера; инвалидация при правках внутри комментария, state-neutral-правка, растущая правка, очистка кэша — покрыто тестами controller.rs :1052–1125.
- Кэш плана fold-ов: сброс при toggle/правке/смене языка — тесты controller.rs :1127–1206; индексация окна по view-строкам, а не записям плана (00134ba) — тесты view_window.rs :168 и render.rs :525–622 (spacers, хвост маркера, состояние строки до окна).
- `find_matches`, жизненный цикл поиска, обход совпаданий внутри свёрнутых fold-ов, лимиты plain-режима — тесты controller.rs :1208–1300, search.rs.
- `selection_text`: скрытые строки маркера с внутренними переносами, границы выделения, UTF-16 — тесты fold.rs :1442–1513.
- `map_doc_span`/`view_row_of`/`remap_selection`/`compute_after_edit` — тесты fold.rs :1331–1440, :1586–1626.
- `goto_match`: wrap-ветвь меряет box строки (`lines.children().item(row)`) — при wrap windowed-отрисовка выключена, индекс ребёнка == view-строка, допущение верно; non-wrap ветвь через `reveal_row` с зажимом — тесты view_window.rs :212–245.
- Каретка при toggle fold-ов (1d22dcc): сохранение/восстановление выделения — тесты fold.rs :1379–1440.
- `pending_value` при IME: внешний value применяется через `set_text` (который перепроецирует textarea, controller.rs :311–319) **до** `commit`, поэтому commit читает уже проектованный view и не затирает внешний value — порядок корректен.
- Ctrl+F по физическому коду (`ev.code() == "KeyF"`, ef18303) — корректно для раскладок.
- Wrap-геометрия и CSS (`style/tailwind.css`: `ce-wrap`, spacers, `ce-composing`) — только DOM, на host-уровне не проверяется.

---

## Пробелы в тестах (сводно)

1. **Cut/copy round-trip со свёрнутым fold-ом** (баг #1): `remove_view_range` через маркер + `expand` — нет.
2. **`first_different_line`** (fold.rs :101–111): нет прямого теста — одинаковые префиксы, одна строка короче другой, расхождение на нулевой строке, хвостовой перенос. Функция используется в `compute_after_edit` (fold.rs :80) и `invalidate_line_states` (controller.rs :224).
3. **Воронка `commit`** (баг #2): путь отказа (`expand → None` → перепроекция → сохранение каретки) — 0 тестов; `component.rs` не покрыт вообще.
4. **`compute_after_edit`**: вставка/удаление строки ровно на границах fold-а (start/end), несколько последовательных правок, соседние fold-ы после вставки строки — частично покрыто (fold.rs :1586–1626), граничные случаи нет.
5. **Wrap-режим**: `apply_wrap_geometry`, wrap-ветвь `goto_match`, переключение `WrapToggle` с восстановлением из localStorage — только DOM; чистую часть (зажим цели скролла по измеренному box) можно вынести и покрыть.
6. **`pending_value`/compositionend**: порядок «внешний value → `set_text` → `commit`» — только DOM-логика, не покрыта.
7. **`invalidate_line_states`**: правка выше всех кэшированных состояний, многострочная вставка, пересекающая начало комментария, пустый старый текст — покрыто частично (controller.rs :1052–1125).

---

## Исправления (выполнены в рабочей копии, не закоммичены)

### Баг #1 — cut через строку маркера

`on_cut` (component.rs) больше не splice-ит view. Новый `fold::remove_view_range_doc` отображает диапазон выделения view-координат в **документный** текст тем же обходом painted-строк, что и `selection_text`: строка маркера → все строки fold-а (внутренние переносы включительно), перенос после строки → перенос документа после соответствующей строки; splice-ится документный текст, результат проходит через `controller.set_text` (он перепроецирует textarea), затем `input`-воронка commit-а получает уже корректный документ. `remove_view_range` (view-splice) остался, но cut им больше не пользуется; при ничего не свёрнутом `remove_view_range_doc` возвращает `None` и работает дефолт браузера, как раньше.

### Баг #2 — каретка при отклонённой правке

Путь отказа в `commit` (component.rs) сохраняет `selection_start`/`selection_end` и `scroll_top` до `set_value(&projected)` и восстанавливает после: выделение зажимается новым `fold::clamp_selection` (порядок границ сохраняется, перевёрнутое выделение не инвертируется), скролл — в новый диапазон (`scroll_height`/`client_height`). Тот же паттерн, что в `toggle_fold` (controller.rs).

### Замечание #3 — guard wrap-эффекта

Watch-эффект wrap-а защищён проверкой root (`root_ref.get_untracked().is_some()`) так же, как root-эффект `Effect::new`; запись настройки в localStorage от mount-состояния не зависит. Ранний возврат `set_wrap` не тронут — guard снимает асимметрию, на которую он опирался.

### Тесты (пробелы #1–#4, #7 закрыты; `cargo test -p app --lib` — 152 passed, 0 failed)

- **fold.rs**: `remove_view_range_doc_removes_the_document_span_the_view_selection_carry` и `remove_view_range_doc_maps_utf16_units_of_a_wide_line` (выделение через маркер даёт ровно тот документный срез, что и клипборд; переносы, select-all, одиночная строка, UTF-16-пары, обратный порядок границ); `a_cut_across_a_marker_survives_the_commit_funnel` (round-trip: cut → `compute_after_edit` → `project` → `expand` возвращает документ, который породил cut — именно этот сценарий раньше отклонялся); `clamp_selection_bounds_the_offsets_to_the_text`; `first_different_line_finds_the_first_changed_row` (прямое покрытие: общий префикс, расхождение на нулевой строке, префикс-документы, хвостовой перенос, пустые документы); граничные `compute_after_edit`: `a_deleted_line_at_a_fold_boundary_retracks_the_fold`, `an_inserted_line_at_a_fold_boundary_shifts_the_fold`, `consecutive_edits_carry_the_fold_step_by_step`, `adjacent_collapsed_folds_both_shift_over_an_inserted_line`.
- **controller.rs**: `an_edit_above_the_whole_cache_rebuilds_from_the_top`, `a_multiline_insertion_above_a_comment_retracks_its_state`, `an_edit_on_an_empty_old_document_starts_the_cache_from_scratch`.
- **Пробелы #5 (wrap-геометрия) и #6 (`pending_value`/IME)** остаются DOM-онли: чистые части не вынесены (рефакторинг отложен), поведение проверяется только в браузере.
