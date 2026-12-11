// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

/**
 * Groups of the built-in icon theme: each is a bucket in the file statistics. Folders and unknown
 * files have none.
 */
export const FILE_TYPE_GROUPS = [
  'image', 'raw', 'vector', 'video', 'audio', 'pdf', 'document', 'spreadsheet', 'presentation', 'text',
  'code', 'web', 'data', 'database', 'archive', 'disk', 'executable', 'font', 'model', 'ebook',
  'certificate', 'torrent', 'shortcut', 'log',
] as const;

export type FileTypeGroup = (typeof FILE_TYPE_GROUPS)[number] | 'folder' | 'other';

const FILE_TYPE_HUES = [
  'rose', 'red', 'coral', 'orange', 'amber', 'yellow', 'lime', 'green', 'emerald', 'teal', 'cyan', 'sky', 'azure',
  'blue', 'indigo', 'violet', 'purple', 'magenta', 'pink', 'silver',
] as const;

/** Icon colours: each hue in a light and a deep tone, one --vela-hue-* token each (tokens.css). */
export const FILE_TYPE_COLORS = FILE_TYPE_HUES.flatMap(hue => [hue, `${hue}-deep`] as const);

export type FileTypeColor = (typeof FILE_TYPE_COLORS)[number];

export interface FileTypeDefinition {
  group: Exclude<FileTypeGroup, 'folder'>;
  /** Icon colour; at most a few types share one, never types that often sit in one folder. */
  color?: FileTypeColor;
  extensions: readonly string[];
  /** Whole file names (lower case) for files without a telling extension. */
  names?: readonly string[];
}

export const RAW_IMAGE_EXTENSIONS: readonly string[] = [
  '3fr', 'arw', 'cr2', 'cr3', 'dng', 'erf', 'kdc', 'mef', 'mos', 'nef', 'nrw', 'orf', 'raf',
  'rw2', 'rwl', 'sr2', 'srf', 'srw',
];

/**
 * File types of the built-in icon theme: each has its own glyph (file-type-icons.ts) and colour.
 * Every extension and name is in one type only. The first type of a group gives the icon and
 * colour of the whole group (statistics). Types without a colour (backup) stay neutral.
 */
export const FILE_TYPES = {
  image: {
    group: 'image',
    color: 'teal',
    extensions: [
      'jpg', 'jpeg', 'jpe', 'jfif', 'png', 'apng', 'gif', 'bmp', 'webp', 'ico', 'icns', 'cur', 'tiff', 'tif', 'avif',
      'heic', 'heif', 'jxl', 'jp2', 'j2k', 'tga', 'dds', 'exr', 'hdr', 'qoi', 'pcx', 'ppm', 'pgm', 'pbm', 'pnm',
      'xbm', 'xpm',
    ],
  },
  layered: {
    group: 'image',
    color: 'sky-deep',
    extensions: ['psd', 'psb', 'xcf', 'kra', 'ora', 'fig', 'sketch', 'xd', 'afphoto', 'afdesign', 'clip'],
  },
  raw: {
    group: 'raw',
    color: 'emerald-deep',
    extensions: RAW_IMAGE_EXTENSIONS,
  },
  vector: {
    group: 'vector',
    color: 'orange-deep',
    extensions: ['svg', 'svgz', 'ai', 'eps', 'cdr', 'emf', 'emz', 'wmf', 'wmz'],
  },
  diagram: {
    group: 'vector',
    color: 'indigo',
    extensions: ['vsd', 'vsdx', 'vsdm', 'vss', 'vssx', 'vst', 'vstx', 'drawio', 'dio', 'dia', 'graphml', 'puml', 'plantuml', 'mmd'],
  },
  video: {
    group: 'video',
    color: 'violet',
    extensions: [
      'mp4', 'mkv', 'avi', 'mov', 'wmv', 'flv', 'webm', 'm4v', 'mpeg', 'mpg', '3gp', 'ogv', 'm2ts', 'vob', 'mxf',
      'f4v', 'rm', 'rmvb', 'asf', 'divx',
    ],
  },
  subtitle: {
    group: 'video',
    color: 'lime',
    extensions: ['srt', 'ass', 'ssa', 'vtt', 'sub', 'sbv'],
  },
  audio: {
    group: 'audio',
    color: 'pink',
    extensions: [
      'mp3', 'wav', 'flac', 'aac', 'ogg', 'oga', 'wma', 'm4a', 'opus', 'aif', 'aiff', 'mid', 'midi', 'alac', 'ape',
      'wv', 'dsf', 'dff', 'mka', 'amr', 'caf', 'au',
    ],
  },
  playlist: {
    group: 'audio',
    color: 'magenta-deep',
    extensions: ['m3u', 'm3u8', 'pls', 'cue', 'xspf', 'wpl', 'asx'],
  },
  pdf: {
    group: 'pdf',
    color: 'red',
    extensions: ['pdf', 'xps', 'oxps'],
  },
  document: {
    group: 'document',
    color: 'blue',
    extensions: ['doc', 'docx', 'docm', 'dot', 'dotx', 'dotm', 'odt', 'ott', 'rtf', 'pages', 'wpd', 'wps', 'one'],
  },
  email: {
    group: 'document',
    color: 'sky',
    extensions: ['eml', 'emlx', 'msg', 'mbox', 'pst', 'ost', 'oft'],
  },
  calendar: {
    group: 'document',
    color: 'rose-deep',
    extensions: ['ics', 'ical', 'vcs'],
  },
  contact: {
    group: 'document',
    color: 'amber-deep',
    extensions: ['vcf', 'vcard'],
  },
  spreadsheet: {
    group: 'spreadsheet',
    color: 'green',
    extensions: ['xls', 'xlsx', 'xlsm', 'xlsb', 'xlt', 'xltx', 'xltm', 'ods', 'ots', 'numbers', 'csv', 'tsv'],
  },
  presentation: {
    group: 'presentation',
    color: 'orange',
    extensions: ['ppt', 'pptx', 'pptm', 'pps', 'ppsx', 'potx', 'potm', 'odp', 'otp', 'thmx'],
  },
  text: {
    group: 'text',
    color: 'silver',
    extensions: ['txt', 'text', 'nfo', 'dic', 'aff'],
    names: ['readme', 'license', 'licence', 'copying', 'notice', 'authors', 'changelog', 'todo'],
  },
  markdown: {
    group: 'text',
    color: 'cyan-deep',
    extensions: ['md', 'markdown', 'mdx', 'rst', 'adoc', 'asciidoc', 'org', 'tex', 'bib'],
  },
  code: {
    group: 'code',
    color: 'amber',
    extensions: [
      'php', 'kt', 'kts', 'swift', 'lua', 'pl', 'pm', 'dart', 'scala', 'hs', 'nix', 'zig', 'r', 'jl', 'ex', 'exs',
      'clj', 'fs', 'fsx', 'qml', 'm', 'mm', 'f', 'f90', 'f95', 'pas', 'vb', 'groovy', 'erl', 'elm', 'ml', 'ino', 'sol',
      'proto', 'graphql', 'gql', 'tf', 'idl', 'v', 'sv', 'vhdl', 'd', 'nim', 'cr', 'svelte', 'astro',
    ],
  },
  c: {
    group: 'code',
    color: 'azure',
    extensions: ['c'],
  },
  header: {
    group: 'code',
    color: 'purple',
    extensions: ['h', 'hpp', 'hh', 'hxx', 'h++', 'inc', 'inl'],
  },
  cpp: {
    group: 'code',
    color: 'magenta',
    extensions: ['cpp', 'cc', 'cxx', 'c++', 'ixx', 'cppm'],
  },
  csharp: {
    group: 'code',
    color: 'violet-deep',
    extensions: ['cs', 'csx'],
  },
  assembly: {
    group: 'code',
    color: 'lime-deep',
    extensions: ['s', 'asm', 'a51', 's43', 'msa'],
  },
  rust: {
    group: 'code',
    color: 'coral-deep',
    extensions: ['rs'],
  },
  python: {
    group: 'code',
    color: 'blue-deep',
    extensions: ['py', 'pyw', 'pyi', 'pyx'],
  },
  javascript: {
    group: 'code',
    color: 'yellow',
    extensions: ['js', 'mjs', 'cjs', 'jsx'],
  },
  typescript: {
    group: 'code',
    color: 'azure-deep',
    extensions: ['ts', 'tsx', 'mts', 'cts'],
  },
  vue: {
    group: 'code',
    color: 'emerald',
    extensions: ['vue'],
  },
  java: {
    group: 'code',
    color: 'red-deep',
    extensions: ['java', 'class'],
  },
  go: {
    group: 'code',
    color: 'cyan',
    extensions: ['go'],
  },
  ruby: {
    group: 'code',
    color: 'rose',
    extensions: ['rb', 'erb', 'gemspec'],
    names: ['gemfile', 'rakefile'],
  },
  notebook: {
    group: 'code',
    color: 'coral',
    extensions: ['ipynb'],
  },
  diff: {
    group: 'code',
    color: 'green-deep',
    extensions: ['diff', 'patch', 'rej'],
  },
  linker: {
    group: 'code',
    color: 'teal-deep',
    extensions: ['ld', 'lds', 'icf', 'sct', 'xcl', 'def'],
  },
  labview: {
    group: 'code',
    color: 'yellow-deep',
    extensions: ['prj', 'cws', 'fp', 'vi', 'vit', 'ctl', 'lvproj', 'lvlib', 'lvclass', 'llb'],
  },
  form: {
    group: 'code',
    color: 'pink-deep',
    extensions: ['uir', 'tui', 'ui', 'xaml', 'glade', 'xib', 'storyboard', 'resx'],
  },
  web: {
    group: 'web',
    color: 'coral',
    extensions: ['html', 'htm', 'xhtml', 'shtml', 'mht', 'mhtml'],
  },
  style: {
    group: 'web',
    color: 'indigo-deep',
    extensions: ['css', 'scss', 'sass', 'less', 'styl', 'pcss'],
  },
  template: {
    group: 'web',
    color: 'lime-deep',
    extensions: ['j2', 'jinja', 'jinja2', 'tmpl', 'tpl', 'liquid', 'hbs', 'mustache', 'ejs', 'twig'],
  },
  json: {
    group: 'data',
    color: 'yellow-deep',
    extensions: ['json', 'jsonc', 'json5', 'jsonl', 'ndjson', 'resjson', 'webmanifest', 'har', 'code-snippets', 'cbor'],
  },
  xml: {
    group: 'data',
    color: 'orange',
    extensions: ['xml', 'xsd', 'xsl', 'xslt', 'dtd', 'xrm-ms', 'manifest', 'adml', 'admx', 'natvis', 'wxs', 'plist', 'rss', 'atom'],
  },
  config: {
    group: 'data',
    color: 'purple-deep',
    extensions: [
      'yaml', 'yml', 'toml', 'ini', 'cfg', 'conf', 'cnf', 'config', 'env', 'properties', 'prefs', 'inf', 'reg',
      'editorconfig', 'npmrc', 'nvmrc', 'prettierrc', 'eslintrc', 'babelrc', 'browserslistrc', 'sldstd',
    ],
    names: ['.env', '.editorconfig', '.npmrc', '.nvmrc', '.prettierrc', '.eslintrc', '.babelrc', '.browserslistrc', '.clang-format', '.clang-tidy'],
  },
  lock: {
    group: 'data',
    color: 'silver-deep',
    extensions: ['lock', 'lockb'],
    names: ['package-lock.json', 'pnpm-lock.yaml', 'yarn.lock'],
  },
  project: {
    group: 'data',
    color: 'violet',
    extensions: [
      'sln', 'slnx', 'csproj', 'vcxproj', 'vcproj', 'vbproj', 'fsproj', 'vcxitems', 'props', 'targets', 'filters',
      'code-workspace', 'sublime-project', 'cbp', 'pro', 'pbxproj', 'uvproj', 'uvprojx', 'uvmpw', 'cproject',
    ],
    names: ['package.json', 'cargo.toml', 'pyproject.toml', 'go.mod', 'pom.xml', 'tsconfig.json', '.project', '.cproject'],
  },
  build: {
    group: 'data',
    color: 'green-deep',
    extensions: ['mk', 'mak', 'make', 'cmake', 'ninja', 'gradle', 'bazel', 'bzl', 'meson', 'just'],
    names: ['makefile', 'gnumakefile', 'cmakelists.txt', 'meson.build', 'build.ninja', 'justfile', 'build.gradle'],
  },
  iar: {
    group: 'data',
    color: 'red-deep',
    extensions: ['ewp', 'eww', 'ewd', 'ewt', 'dep'],
  },
  docker: {
    group: 'data',
    color: 'sky',
    extensions: ['dockerfile', 'dockerignore', 'containerfile'],
    names: ['dockerfile', 'containerfile', '.dockerignore', 'docker-compose.yml', 'docker-compose.yaml', 'compose.yml', 'compose.yaml'],
  },
  git: {
    group: 'data',
    color: 'coral-deep',
    extensions: ['gitignore', 'gitattributes', 'gitmodules', 'gitkeep'],
    names: ['.gitignore', '.gitattributes', '.gitmodules', '.gitconfig', '.gitkeep', '.mailmap', '.git-blame-ignore-revs'],
  },
  mapfile: {
    group: 'data',
    color: 'yellow',
    extensions: ['map', 'lst', 'sym'],
  },
  bus: {
    group: 'data',
    color: 'cyan',
    extensions: ['dbc', 'a2l', 'cdd', 'odx', 'pdx', 'arxml', 'ldf', 'kcd', 'eds', 'dcf', 'fibex'],
  },
  geo: {
    group: 'data',
    color: 'emerald-deep',
    extensions: ['kml', 'kmz', 'gpx', 'geojson', 'shp', 'shx', 'gpkg', 'osm', 'tcx', 'fit'],
  },
  translation: {
    group: 'data',
    color: 'indigo',
    extensions: ['po', 'pot', 'mo', 'qm', 'xlf', 'xliff', 'strings', 'resw'],
  },
  database: {
    group: 'database',
    color: 'azure',
    extensions: [
      'db', 'sqlite', 'sqlite3', 'db3', 'mdb', 'accdb', 'dbf', 'mdf', 'ndf', 'duckdb', 'ldb', 'frm', 'ibd',
      'db-wal', 'db-shm', 'db-journal', 'sqlite-wal', 'sqlite-shm', 'kdb', 'realm', 'journal',
    ],
  },
  sql: {
    group: 'database',
    color: 'pink',
    extensions: ['sql', 'psql', 'pgsql', 'mysql', 'ddl', 'dml'],
  },
  archive: {
    group: 'archive',
    color: 'amber',
    extensions: [
      'zip', 'rar', '7z', 'tar', 'gz', 'tgz', 'bz2', 'tbz', 'tbz2', 'xz', 'txz', 'zst', 'lz', 'lz4', 'lzma', 'cab', 'z',
      'arj', 'lzh', 'br', 'asar',
    ],
  },
  package: {
    group: 'archive',
    color: 'lime',
    extensions: ['jar', 'war', 'ear', 'whl', 'egg', 'nupkg', 'snupkg', 'gem', 'crx', 'crx3', 'xpi', 'vsix', 'pak', 'unitypackage'],
  },
  disk: {
    group: 'disk',
    color: 'silver',
    extensions: ['iso', 'img', 'dmg', 'vhd', 'vhdx', 'vmdk', 'vdi', 'qcow2', 'wim', 'esd', 'ova', 'ovf', 'toast'],
  },
  installer: {
    group: 'disk',
    color: 'teal-deep',
    extensions: [
      'msi', 'msix', 'msixbundle', 'appx', 'appxbundle', 'msm', 'msp', 'deb', 'rpm', 'apk', 'aab', 'xapk', 'pkg',
      'flatpak', 'flatpakref', 'snap', 'appimage',
    ],
  },
  executable: {
    group: 'executable',
    color: 'red',
    extensions: ['exe', 'com', 'app', 'scr', 'run', 'gadget'],
  },
  script: {
    group: 'executable',
    color: 'emerald',
    extensions: ['sh', 'bash', 'zsh', 'fish', 'ksh', 'csh', 'tcsh', 'bat', 'cmd', 'vbs', 'vbe', 'wsf', 'ahk', 'au3', 'tcl', 'nsi', 'nsh', 'scpt', 'command'],
  },
  powershell: {
    group: 'executable',
    color: 'blue',
    extensions: ['ps1', 'psm1', 'psd1', 'ps1xml'],
  },
  library: {
    group: 'executable',
    color: 'cyan-deep',
    extensions: ['dll', 'so', 'dylib', 'sys', 'drv', 'lib', 'a', 'ocx', 'tlb', 'olb', 'winmd', 'mui', 'pyd', 'node', 'wasm', 'exp', 'pdb', 'ax', 'cpl', 'efi', 'pri'],
  },
  firmware: {
    group: 'executable',
    color: 'rose',
    extensions: ['bin', 'hex', 'ihex', 'ihx', 's19', 's28', 's37', 'srec', 'mot', 'elf', 'axf', 'out', 'dfu', 'uf2', 'dat', 'dmp', 'mdmp', 'pb', 'binarypb', 'rom', 'fw'],
  },
  font: {
    group: 'font',
    color: 'magenta',
    extensions: ['ttf', 'otf', 'ttc', 'otc', 'woff', 'woff2', 'fon', 'fnt', 'pfb', 'pfm', 'eot'],
  },
  model: {
    group: 'model',
    color: 'violet-deep',
    extensions: ['obj', 'fbx', 'blend', 'glb', 'gltf', 'ply', 'dae', '3ds', 'max', 'ma', 'mb', 'c4d', 'usd', 'usda', 'usdc', 'usdz', 'x3d', 'wrl', 'abc'],
  },
  print3d: {
    group: 'model',
    color: 'orange-deep',
    extensions: ['stl', '3mf', 'amf', 'gcode', 'gco', 'bgcode'],
  },
  cadPart: {
    group: 'model',
    color: 'sky-deep',
    extensions: ['sldprt', 'sldlfp', 'ipt', 'par', 'psm', 'prt', 'f3d', 'fcstd', 'scad', 'catpart'],
  },
  cadAssembly: {
    group: 'model',
    color: 'amber-deep',
    extensions: ['sldasm', 'iam', 'catproduct'],
  },
  cadDrawing: {
    group: 'model',
    color: 'magenta-deep',
    extensions: ['slddrw', 'slddrt', 'sldblk', 'idw', 'dwg', 'dxf', 'dwf', 'dwfx', 'dft', 'drw', 'catdrawing'],
  },
  cadExchange: {
    group: 'model',
    color: 'pink-deep',
    extensions: ['step', 'stp', 'iges', 'igs', 'x_t', 'x_b', 'sat', 'jt', '3dxml', 'ifc'],
  },
  pcb: {
    group: 'model',
    color: 'purple-deep',
    extensions: ['kicad_pcb', 'kicad_sch', 'kicad_pro', 'kicad_sym', 'kicad_mod', 'brd', 'sch', 'gbr', 'ger', 'gtl', 'gbl', 'drl', 'pcbdoc', 'schdoc', 'prjpcb'],
  },
  ebook: {
    group: 'ebook',
    color: 'purple',
    extensions: ['epub', 'mobi', 'azw', 'azw3', 'fb2', 'djvu', 'cbz', 'cbr', 'chm', 'hlp'],
  },
  certificate: {
    group: 'certificate',
    color: 'rose-deep',
    extensions: ['pem', 'crt', 'cer', 'der', 'key', 'p12', 'pfx', 'p7b', 'p7c', 'csr', 'pub', 'gpg', 'pgp', 'asc', 'sig', 'kdbx', 'keystore', 'jks', 'cat'],
    names: ['id_rsa', 'id_ed25519', 'id_ecdsa', 'authorized_keys', 'known_hosts'],
  },
  checksum: {
    group: 'certificate',
    color: 'indigo-deep',
    extensions: ['md5', 'sha1', 'sha256', 'sha512', 'sfv', 'crc'],
  },
  torrent: {
    group: 'torrent',
    color: 'blue-deep',
    extensions: ['torrent'],
  },
  shortcut: {
    group: 'shortcut',
    color: 'azure-deep',
    extensions: ['lnk', 'desktop', 'url', 'webloc', 'library-ms', 'search-ms', 'customdestinations-ms', 'automaticdestinations-ms'],
  },
  log: {
    group: 'log',
    color: 'silver-deep',
    extensions: ['log', 'log1', 'log2', 'odl', 'etl', 'evtx', 'aodl', 'blf', 'trc', 'mf4', 'mdf4'],
  },
  backup: {
    group: 'other',
    extensions: ['bak', 'old', 'orig', 'backup', 'tmp', 'temp', 'swp', 'swo', 'part', 'crdownload', 'partial', 'cache', 'chk'],
  },
} satisfies Record<string, FileTypeDefinition>;

export type FileTypeId = keyof typeof FILE_TYPES;
