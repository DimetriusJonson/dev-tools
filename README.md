## Developer tools

<img src=".github/app_screen.png" alt="Dev tools screen" />

1) Formatting XML, JSON
2) Escape/Unescape XML, JSON, URL
3) Compare text
4) Share file
5) Supporting large files
6) Rest client

Web version: https://dev-tools-rust.vercel.app

There are also standalone applications for Windows, Linux, and Mac OS.

<img src=".github/app_rest_client.png" alt="Dev tools rest client screen" />

https://github.com/DimetriusJonson/dev-tools/releases

The standalone app listens on port 3005 by default. This can be changed using command-line arguments.<br>
For example,<br>
    webdev_useful_tools.exe --port 3067<br>
<br>
The standalone app also uses the default remote server "https://dev-tools-rust.vercel.app" for the "Share File" feature.
The server address can be changed using a command-line argument.<br>
For example,<br>
    webdev_useful_tools.exe --remote-server-url https://custom-server<br>
<br>
By default, the standalone application starts a local server.<br>
You can disable server startup with the --no-start-server option.<br>
For example, <br>
    webdev_useful_tools.exe --no-start-server<br>
The application will work with the server specified in the --remote-server-url option.

Build standolone app: just build

### Global variables

Named values can be pasted into a request as a template: `{{ name }}`. A name is
`[A-Za-z_][A-Za-z0-9_]*`, at most 64 characters, and is matched case-insensitively.
Templates are substituted in query values, header values, the body, Form-encode and
multipart field values, but not in the host, the path, query parameter names, header
names or file paths. Substitution is a single pass, so a value that itself contains
`{{ other }}` is sent as written, and a template that cannot be resolved blocks the
request instead of being sent literally.

A variable is either plain or secure:

- a plain value lives in the browser's IndexedDB, so it is available on the web too;
- a secure value lives only in the OS credential store (Keychain, Credential Manager,
  Secret Service) and is read by the embedded desktop server at send time. The page
  never receives it unless the eye button reveals it, and the auto-hide closes it again
  after 15 seconds. This is desktop-only; the web build has no secure column and
  refuses a secure template.

The `Raw` request tab masks secure values as `********`. A request that still contains a
template cannot be exported as cURL, because the command would carry the placeholder.
The same variables work in the WSDL client (envelope and user headers). The app cannot
stop a server from echoing a secret back in a response, so a saved response may contain
one.

