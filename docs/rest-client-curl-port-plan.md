# План портирования Rest client

## 0. Что есть сейчас

| Область | Rust (`dev-tools`) | Svelte-эталон (`dev_tools_svelte`) |
|---|---|---|
| Form-encode | `request_body_form.rs`, `request_body_form_panel.rs`; кодирование через `HashMap`, дубли имён запрещены | `RestReqParamsBody.svelte`, `encodeForm`/`parseForm`; порядок и дубли сохраняются |
| Парсер cURL | `app/src/common/curl_parser/*`, `pest` + `curl.pest` | `curl/tokenize.ts`, `curl/parse.ts` |
| Генератор cURL | `util/curl_builder.rs` | `curl/build.ts` |
| Импорт | `rest_client_curl_button.rs` | `explorer-store.svelte.ts::importCurl` |

Ключевое расхождение: в Svelte есть отдельная вкладка **Form** (`multipart`) в дополнение к **Form-encode** (`application/x-www-form-urlencoded`). В Rust multipart-модели нет вообще. Это влияет на пункты 2 и 3.

---

## 1. Зафиксировать границы

1. **Form-encode** — это `application/x-www-form-urlencoded`, а не multipart-вкладка `Form`.
2. Для multipart нужно отдельное решение, потому что эталонный парсер умеет `-F`, `--form-string` и разбор multipart-дампа, а в Rust нет ни `RequestBodyKind::Multipart`, ни таблиц полей/файлов. Варианты:
   - **A (рекомендуется для текущей задачи):** multipart не портировать; при импорте `-F`/multipart-тела возвращать понятную ошибку «multipart не поддерживается», а не терять данные молча.
   - **B:** сначала добавить полноценную вкладку `Form` (модель, хранение, UI, отправка, генератор), затем портировать парсер 1:1.
3. Валидация Svelte (красные точки, `validateProperties('form')`, `name-required`, управляющие символы) в Rust отсутствует как система. Её портирование — отдельный этап; в базовый объём Form-encode включаем только корректное кодирование, порядок, дубли и Content-Type.

---

## 2. Пункт 1 — Form-encode

### 2.1. Модель
`app/src/domain/rest_client/model/request_body_form.rs`

- Заменить кодирование через `HashMap` на упорядоченный список пар:
  - `to_urlencoded_string()` должен сериализовать `Vec<(String, String)>` через `serde_urlencoded` (он сохраняет порядок и дубли, кодирует пробел как `+`).
- Добавить конструктор/метод заполнения из `Vec<(String, String)>` для импорта.
- Оставить `to_json`/`read_from_store` совместимыми с текущим форматом хранения.

### 2.2. Панель
`app/src/domain/rest_client/ui/request_body_form_panel.rs`

- Убрать запрет на одинаковые имена (сейчас сравнение `to_lowercase`), чтобы поведение совпадало с Svelte PropertyEditor.
- Оставить независимость таблицы от текстового буфера.

### 2.3. Отправка
`app/src/domain/rest_client/ui/request_params_url.rs`

Сейчас `Content-Type` добавляется только если:
- метод `POST`/`PUT`,
- непустой **текстовый** буфер.

Для Form-encode это не работает: буфер пуст, тело берётся из таблицы. Исправить:

- Сначала вычислять итоговое тело через `RequestParams::get_body()`.
- Добавлять `Content-Type: application/x-www-form-urlencoded`, если итоговое тело непустое и заголовок не задан вручную.
- Убрать зависимость от метода (эталон отправляет Content-Type для любого непустого тела).

### 2.4. Проверки
- `name=John Doe` → `name=John+Doe`.
- `a=1&a=2` сохраняет обе строки и порядок.
- Пустая таблица → пустое тело, Content-Type не добавляется.
- Переключение JSON/XML/Text/Form-encode не переносит данные между буфером и таблицей.

---

## 3. Пункт 2 — замена парсера cURL

### 3.1. Новые файлы
Вместо `curl.pest` + `parser.rs`:

- `app/src/common/curl_parser/tokenizer.rs` — порт `tokenize.ts`.
- `app/src/common/curl_parser/parser.rs` — порт `parse.ts`.
- `app/src/common/curl_parser/parsed_request.rs` — новая структура результата.
- `app/src/common/curl_parser/mod.rs` — экспорты.
- Удалить `app/src/common/curl_parser/curl.pest`.

### 3.2. Модель результата
Заменить `ParsedRequest` с `HeaderMap` на структуру без потери порядка:

```rust
pub struct ParsedCurl {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: String,
    pub body_type: RequestBodyKind,
    pub form: Vec<(String, String)>,
}
```

Причины:
- `HeaderMap` теряет порядок и схлопывает дубли;
- эталон принимает произвольные имена заголовков и проверяет их позже;
- форма хранится отдельно от текстового буфера.

### 3.3. Токенизатор (порт `tokenize.ts`)
Реализовать:

- POSIX одинарные кавычки;
- двойные кавычки с экранированием только `$`, `` ` ``, `"`, `\`, переноса строки;
- bash ANSI-C `$'…'`: `\n \r \t \a \b \f \v \e \\ \' \" \? \$`, `\xHH`, `\uHHHH`, `\UHHHHHHHH`, octal;
- пустые кавычки как отдельный токен;
- продолжение строки `\` + newline;
- cmd.exe-формат `^"…^"` и `%%`.

### 3.4. Парсер (порт `parse.ts`)
Портировать:

- нормализацию cmd/POSIX;
- флаги:
  - `-X/--request`, `-H/--header`;
  - `-d/--data`, `--data-raw`, `--data-binary`, `--data-ascii`;
  - `--data-urlencode`;
  - `--url`;
  - `-b/--cookie`, `-A/--user-agent`, `-e/--referer`, `-u/--user`;
  - игнорируемые флаги и флаги со значением;
- правило «первый не-флаг — URL»;
- объединение body-частей через `&`;
- определение типа тела:
  - `Content-Type` → `json`/`xml`/`form`;
  - без заголовка — sniff по `{`, `[`, `<`;
  - JSON проверять `serde_json`, XML — `quick-xml`;
- деэкранирование импортированного тела по логике `unescapeImportedBody`;
- `--data-urlencode` с семантикой `encodeURIComponent` (не `application/x-www-form-urlencoded`);
- метод по умолчанию `POST` при теле/форме, иначе `GET`; верхний регистр;
- URL **не нормализовать** и не добавлять `http://` (эталон этого не делает).

Для Form-encode:
- тело с `application/x-www-form-urlencoded` → `form: Vec<(String,String)>`, `body: ""`, `body_type: Formencoded`;
- разбор через `serde_urlencoded::from_str::<Vec<(String, String)>>`.

### 3.5. Multipart
Если выбран вариант A:
- ветки `-F`, `--form-string`, `parseMultipartBody`, `cmdWrappedPayload` не портировать;
- при обнаружении multipart-команды/тела возвращать `Err("Multipart/form-data не поддерживается")`;
- не подменять multipart формой, чтобы не отправлять неверный запрос.

### 3.6. Удаление pest
- `Cargo.toml` workspace: удалить `pest`, `pest_derive`.
- `app/Cargo.toml`: удалить оба dependency.
- Удалить `curl.pest`.
- После сборки `Cargo.lock` очистится от `pest`, `pest_derive`, `pest_generator`, `pest_meta`.

---

## 4. Пункт 3 — замена генератора cURL

Файл: `app/src/domain/rest_client/util/curl_builder.rs`.

Удалить:
- `build_curl_cmd` со старой логикой;
- `win_cmd_escape`;
- `escape_string`.

Оставить публичные обёртки `build_curl_bash_cmd` / `build_curl_win_cmd` и переписать их по `build.ts`.

### 4.1. POSIX
- executable: `curl`;
- кавычки: `'…'`, внутри `'` → `'\''`;
- разделитель: обычный пробел, команда в одну строку;
- порядок: `curl --request METHOD -H … --data-raw … 'URL'`;
- `--request` всегда, включая `GET`;
- URL — последним аргументом.

### 4.2. Windows
- executable: `curl.exe`;
- URL сразу после executable;
- разделитель: ` ^\r\n`;
- кавычки: `"…"`;
- внутри: CR/LF заменяются пробелом, `\` → `\\`, `"` → `\"`;
- `%` не экранируется;
- `&`, `|`, `<`, `>` не экранируются каретой (внутри кавычек cmd их не разбирает);
- порядок: `curl.exe "URL" ^\r\n--request METHOD ^\r\n-H … ^\r\n--data-raw …`.

### 4.3. Тело и заголовки
- Заголовки с пустым именем пропускаются.
- `Content-Type` автоматически **не добавляется** (как в эталоне).
- Тело:
  - для Form-encode — `to_urlencoded_string()` из таблицы;
  - для Text/JSON/XML — текстовый буфер;
  - пустое тело → `--data-raw` не добавляется.
- Метод приводится к верхнему регистру.

### 4.4. Multipart
До появления multipart-модели ветку `--form` не добавлять. Если вкладка `Form` появится позже — добавить:
- `--form 'name=value'`;
- `--form 'name=@path;filename=alias'`;
- удаление `Content-Type` из списка заголовков.

---

## 5. Связка импорта

`app/src/domain/rest_client/ui/rest_client_curl_button.rs`

- Перейти на `ParsedCurl`.
- Записывать:
  - `Url`, `Method`;
  - `Headers` — из `Vec<(String,String)>`, сохраняя порядок;
  - для `Formencoded` — `BodyFormencoded` как JSON-массив пар + `BodyType = "formencoded"`, `Body = ""`;
  - для остальных — `Body` + `BodyType`;
- Не добавлять `Accept: */*` и Content-Type по умолчанию (эталон их не добавляет).
- Ошибку парсера показывать через `show_error`.

Текущий формат хранения заголовков — строки `Name:Value`. Он сохраняет порядок, но не сохраняет переводы строк в значении заголовка. Если нужна полная аналогия, можно перейти на JSON-массив с обратной совместимостью чтения старых строк; это отдельное решение.

---

## 6. Порядок работ

1. Form-encode: упорядоченное кодирование, дубли, Content-Type при отправке.
2. Новый `ParsedCurl` + токенизатор.
3. Парсер без multipart (или с multipart, если выбран вариант B).
4. Новый генератор POSIX/Windows.
5. Переписать импорт на новый парсер.
6. Удалить `pest` и `curl.pest`.
7. Тесты и проверки.

---

## 7. Проверка

Обязательные команды:

```bash
cargo check -p app --target wasm32-unknown-unknown
cargo check -p server
cargo check -p model
```

Юнит-тесты (добавить в модули парсера/генератора, перенести ключевые кейсы из `rest.test.ts`):

- POSIX-команда с заголовками и JSON;
- Windows `curl.exe` с экранированными кавычками;
- cmd.exe с `^"…^"` и `%%`;
- bash ANSI-C `$'…'`;
- XML/JSON с `\"` и `\n` внутри обычных кавычек;
- JSON, где `\n` — реальное содержимое строки;
- пустые кавычки;
- `application/x-www-form-urlencoded` → таблица Form-encode;
- bare URL → GET;
- не-cURL → `None`/ошибка;
- точный вывод POSIX и Windows;
- round-trip «сгенерировали → распарсили» для обоих shell.

Ручные проверки:

- импорт cURL заполняет Form-encode, текстовый буфер остаётся пустым;
- дубли `a=1&a=2` не схлопываются;
- запрос с Form-encode отправляет правильный `Content-Type`;
- экспорт с `'` в теле даёт корректный POSIX;
- экспорт Windows не ломается на `%`, `"`, `&`;
- после удаления `pest` проект собирается без него.

---

## 8. Риски

1. **Multipart** — главный разрыв с эталоном; без решения по нему нельзя портировать парсер и генератор на 100%.
2. **Заголовки** — `HeaderMap` теряет порядок/дубли; нужен `Vec<(String,String)>`.
3. **Form-encode и Content-Type** — текущая проверка смотрит на текстовый буфер, а не на итоговое тело.
4. **URL** — старый парсер добавляет `http://` и `/`; новый должен сохранять URL как есть.
5. **Валидация** — без неё Form-encode не получит красные подсказки и блокировку отправки, как в Svelte. Это отдельный объём работ.
