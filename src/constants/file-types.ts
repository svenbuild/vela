// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

/**
 * Colour groups of the built-in icon theme: each has a --vela-type-* token and a bucket in the
 * file statistics. Folders and unknown files have none.
 */
export const FILE_TYPE_GROUPS = [
  'image', 'raw', 'vector', 'video', 'audio', 'pdf', 'document', 'spreadsheet', 'presentation', 'text',
  'code', 'web', 'data', 'database', 'archive', 'disk', 'executable', 'font', 'model', 'ebook',
  'certificate', 'torrent', 'shortcut', 'log',
] as const;

export type FileTypeGroup = (typeof FILE_TYPE_GROUPS)[number] | 'folder' | 'other';

export interface FileTypeDefinition {
  group: Exclude<FileTypeGroup, 'folder'>;
  extensions: readonly string[];
  /** Whole file names (lower case) for files without a telling extension. */
  names?: readonly string[];
}

export const RAW_IMAGE_EXTENSIONS: readonly string[] = [
  '3fr', 'arw', 'cr2', 'cr3', 'dng', 'erf', 'kdc', 'mef', 'mos', 'nef', 'nrw', 'orf', 'raf',
  'rw2', 'rwl', 'sr2', 'srf', 'srw',
];

/**
 * File types of the built-in icon theme: each has its own glyph (file-type-icons.ts) and the
 * colour of its group. Every extension and name is in one type only. The first type of a group
 * is the icon of the whole group (statistics).
 */
export const FILE_TYPES = {
  image: {
    group: 'image',
    extensions: [
      'jpg', 'jpeg', 'jpe', 'jfif', 'png', 'apng', 'gif', 'bmp', 'webp', 'ico', 'icns', 'cur', 'tiff', 'tif', 'avif',
      'heic', 'heif', 'jxl', 'jp2', 'j2k', 'tga', 'dds', 'exr', 'hdr', 'qoi', 'pcx', 'ppm', 'pgm', 'pbm', 'pnm',
      'xbm', 'xpm',
    ],
  },
  layered: {
    group: 'image',
    extensions: ['psd', 'psb', 'xcf', 'kra', 'ora', 'fig', 'sketch', 'xd', 'afphoto', 'afdesign', 'clip'],
  },
  raw: {
    group: 'raw',
    extensions: RAW_IMAGE_EXTENSIONS,
  },
  vector: {
    group: 'vector',
    extensions: ['svg', 'svgz', 'ai', 'eps', 'cdr', 'emf', 'emz', 'wmf', 'wmz'],
  },
  diagram: {
    group: 'vector',
    extensions: ['vsd', 'vsdx', 'vsdm', 'vss', 'vssx', 'vst', 'vstx', 'drawio', 'dio', 'dia', 'graphml', 'puml', 'plantuml', 'mmd'],
  },
  video: {
    group: 'video',
    extensions: [
      'mp4', 'mkv', 'avi', 'mov', 'wmv', 'flv', 'webm', 'm4v', 'mpeg', 'mpg', '3gp', 'ogv', 'm2ts', 'vob', 'mxf',
      'f4v', 'rm', 'rmvb', 'asf', 'divx',
    ],
  },
  subtitle: {
    group: 'video',
    extensions: ['srt', 'ass', 'ssa', 'vtt', 'sub', 'sbv'],
  },
  audio: {
    group: 'audio',
    extensions: [
      'mp3', 'wav', 'flac', 'aac', 'ogg', 'oga', 'wma', 'm4a', 'opus', 'aif', 'aiff', 'mid', 'midi', 'alac', 'ape',
      'wv', 'dsf', 'dff', 'mka', 'amr', 'caf', 'au',
    ],
  },
  playlist: {
    group: 'audio',
    extensions: ['m3u', 'm3u8', 'pls', 'cue', 'xspf', 'wpl', 'asx'],
  },
  pdf: {
    group: 'pdf',
    extensions: ['pdf', 'xps', 'oxps'],
  },
  document: {
    group: 'document',
    extensions: ['doc', 'docx', 'docm', 'dot', 'dotx', 'dotm', 'odt', 'ott', 'rtf', 'pages', 'wpd', 'wps', 'one'],
  },
  email: {
    group: 'document',
    extensions: ['eml', 'emlx', 'msg', 'mbox', 'pst', 'ost', 'oft'],
  },
  calendar: {
    group: 'document',
    extensions: ['ics', 'ical', 'vcs'],
  },
  contact: {
    group: 'document',
    extensions: ['vcf', 'vcard'],
  },
  spreadsheet: {
    group: 'spreadsheet',
    extensions: ['xls', 'xlsx', 'xlsm', 'xlsb', 'xlt', 'xltx', 'xltm', 'ods', 'ots', 'numbers', 'csv', 'tsv'],
  },
  presentation: {
    group: 'presentation',
    extensions: ['ppt', 'pptx', 'pptm', 'pps', 'ppsx', 'potx', 'potm', 'odp', 'otp', 'thmx'],
  },
  text: {
    group: 'text',
    extensions: ['txt', 'text', 'nfo', 'dic', 'aff'],
    names: ['readme', 'license', 'licence', 'copying', 'notice', 'authors', 'changelog', 'todo'],
  },
  markdown: {
    group: 'text',
    extensions: ['md', 'markdown', 'mdx', 'rst', 'adoc', 'asciidoc', 'org', 'tex', 'bib'],
  },
  code: {
    group: 'code',
    extensions: [
      'php', 'kt', 'kts', 'swift', 'lua', 'pl', 'pm', 'dart', 'scala', 'hs', 'nix', 'zig', 'r', 'jl', 'ex', 'exs',
      'clj', 'fs', 'fsx', 'qml', 'm', 'mm', 'f', 'f90', 'f95', 'pas', 'vb', 'groovy', 'erl', 'elm', 'ml', 'ino', 'sol',
      'proto', 'graphql', 'gql', 'tf', 'idl', 'v', 'sv', 'vhdl', 'd', 'nim', 'cr', 'svelte', 'astro',
    ],
  },
  c: {
    group: 'code',
    extensions: ['c'],
  },
  header: {
    group: 'code',
    extensions: ['h', 'hpp', 'hh', 'hxx', 'h++', 'inc', 'inl'],
  },
  cpp: {
    group: 'code',
    extensions: ['cpp', 'cc', 'cxx', 'c++', 'ixx', 'cppm'],
  },
  csharp: {
    group: 'code',
    extensions: ['cs', 'csx'],
  },
  assembly: {
    group: 'code',
    extensions: ['s', 'asm', 'a51', 's43', 'msa'],
  },
  rust: {
    group: 'code',
    extensions: ['rs'],
  },
  python: {
    group: 'code',
    extensions: ['py', 'pyw', 'pyi', 'pyx'],
  },
  javascript: {
    group: 'code',
    extensions: ['js', 'mjs', 'cjs', 'jsx'],
  },
  typescript: {
    group: 'code',
    extensions: ['ts', 'tsx', 'mts', 'cts'],
  },
  vue: {
    group: 'code',
    extensions: ['vue'],
  },
  java: {
    group: 'code',
    extensions: ['java', 'class'],
  },
  go: {
    group: 'code',
    extensions: ['go'],
  },
  ruby: {
    group: 'code',
    extensions: ['rb', 'erb', 'gemspec'],
    names: ['gemfile', 'rakefile'],
  },
  notebook: {
    group: 'code',
    extensions: ['ipynb'],
  },
  diff: {
    group: 'code',
    extensions: ['diff', 'patch', 'rej'],
  },
  linker: {
    group: 'code',
    extensions: ['ld', 'lds', 'icf', 'sct', 'xcl', 'def'],
  },
  labview: {
    group: 'code',
    extensions: ['prj', 'cws', 'fp', 'vi', 'vit', 'ctl', 'lvproj', 'lvlib', 'lvclass', 'llb'],
  },
  form: {
    group: 'code',
    extensions: ['uir', 'tui', 'ui', 'xaml', 'glade', 'xib', 'storyboard', 'resx'],
  },
  web: {
    group: 'web',
    extensions: ['html', 'htm', 'xhtml', 'shtml', 'mht', 'mhtml'],
  },
  style: {
    group: 'web',
    extensions: ['css', 'scss', 'sass', 'less', 'styl', 'pcss'],
  },
  template: {
    group: 'web',
    extensions: ['j2', 'jinja', 'jinja2', 'tmpl', 'tpl', 'liquid', 'hbs', 'mustache', 'ejs', 'twig'],
  },
  json: {
    group: 'data',
    extensions: ['json', 'jsonc', 'json5', 'jsonl', 'ndjson', 'resjson', 'webmanifest', 'har', 'code-snippets', 'cbor'],
  },
  xml: {
    group: 'data',
    extensions: ['xml', 'xsd', 'xsl', 'xslt', 'dtd', 'xrm-ms', 'manifest', 'adml', 'admx', 'natvis', 'wxs', 'plist', 'rss', 'atom'],
  },
  config: {
    group: 'data',
    extensions: [
      'yaml', 'yml', 'toml', 'ini', 'cfg', 'conf', 'cnf', 'config', 'env', 'properties', 'prefs', 'inf', 'reg',
      'editorconfig', 'npmrc', 'nvmrc', 'prettierrc', 'eslintrc', 'babelrc', 'browserslistrc', 'sldstd',
    ],
    names: ['.env', '.editorconfig', '.npmrc', '.nvmrc', '.prettierrc', '.eslintrc', '.babelrc', '.browserslistrc', '.clang-format', '.clang-tidy'],
  },
  lock: {
    group: 'data',
    extensions: ['lock', 'lockb'],
    names: ['package-lock.json', 'pnpm-lock.yaml', 'yarn.lock'],
  },
  project: {
    group: 'data',
    extensions: [
      'sln', 'slnx', 'csproj', 'vcxproj', 'vcproj', 'vbproj', 'fsproj', 'vcxitems', 'props', 'targets', 'filters',
      'code-workspace', 'sublime-project', 'cbp', 'pro', 'pbxproj', 'uvproj', 'uvprojx', 'uvmpw', 'cproject',
    ],
    names: ['package.json', 'cargo.toml', 'pyproject.toml', 'go.mod', 'pom.xml', 'tsconfig.json', '.project', '.cproject'],
  },
  build: {
    group: 'data',
    extensions: ['mk', 'mak', 'make', 'cmake', 'ninja', 'gradle', 'bazel', 'bzl', 'meson', 'just'],
    names: ['makefile', 'gnumakefile', 'cmakelists.txt', 'meson.build', 'build.ninja', 'justfile', 'build.gradle'],
  },
  iar: {
    group: 'data',
    extensions: ['ewp', 'eww', 'ewd', 'ewt', 'dep'],
  },
  docker: {
    group: 'data',
    extensions: ['dockerfile', 'dockerignore', 'containerfile'],
    names: ['dockerfile', 'containerfile', '.dockerignore', 'docker-compose.yml', 'docker-compose.yaml', 'compose.yml', 'compose.yaml'],
  },
  git: {
    group: 'data',
    extensions: ['gitignore', 'gitattributes', 'gitmodules', 'gitkeep'],
    names: ['.gitignore', '.gitattributes', '.gitmodules', '.gitconfig', '.gitkeep', '.mailmap', '.git-blame-ignore-revs'],
  },
  mapfile: {
    group: 'data',
    extensions: ['map', 'lst', 'sym'],
  },
  bus: {
    group: 'data',
    extensions: ['dbc', 'a2l', 'cdd', 'odx', 'pdx', 'arxml', 'ldf', 'kcd', 'eds', 'dcf', 'fibex'],
  },
  geo: {
    group: 'data',
    extensions: ['kml', 'kmz', 'gpx', 'geojson', 'shp', 'shx', 'gpkg', 'osm', 'tcx', 'fit'],
  },
  translation: {
    group: 'data',
    extensions: ['po', 'pot', 'mo', 'qm', 'xlf', 'xliff', 'strings', 'resw'],
  },
  database: {
    group: 'database',
    extensions: [
      'db', 'sqlite', 'sqlite3', 'db3', 'mdb', 'accdb', 'dbf', 'mdf', 'ndf', 'duckdb', 'ldb', 'frm', 'ibd',
      'db-wal', 'db-shm', 'db-journal', 'sqlite-wal', 'sqlite-shm', 'kdb', 'realm', 'journal',
    ],
  },
  sql: {
    group: 'database',
    extensions: ['sql', 'psql', 'pgsql', 'mysql', 'ddl', 'dml'],
  },
  archive: {
    group: 'archive',
    extensions: [
      'zip', 'rar', '7z', 'tar', 'gz', 'tgz', 'bz2', 'tbz', 'tbz2', 'xz', 'txz', 'zst', 'lz', 'lz4', 'lzma', 'cab', 'z',
      'arj', 'lzh', 'br', 'asar',
    ],
  },
  package: {
    group: 'archive',
    extensions: ['jar', 'war', 'ear', 'whl', 'egg', 'nupkg', 'snupkg', 'gem', 'crx', 'crx3', 'xpi', 'vsix', 'pak', 'unitypackage'],
  },
  disk: {
    group: 'disk',
    extensions: ['iso', 'img', 'dmg', 'vhd', 'vhdx', 'vmdk', 'vdi', 'qcow2', 'wim', 'esd', 'ova', 'ovf', 'toast'],
  },
  installer: {
    group: 'disk',
    extensions: [
      'msi', 'msix', 'msixbundle', 'appx', 'appxbundle', 'msm', 'msp', 'deb', 'rpm', 'apk', 'aab', 'xapk', 'pkg',
      'flatpak', 'flatpakref', 'snap', 'appimage',
    ],
  },
  executable: {
    group: 'executable',
    extensions: ['exe', 'com', 'app', 'scr', 'run', 'gadget'],
  },
  script: {
    group: 'executable',
    extensions: ['sh', 'bash', 'zsh', 'fish', 'ksh', 'csh', 'tcsh', 'bat', 'cmd', 'vbs', 'vbe', 'wsf', 'ahk', 'au3', 'tcl', 'nsi', 'nsh', 'scpt', 'command'],
  },
  powershell: {
    group: 'executable',
    extensions: ['ps1', 'psm1', 'psd1', 'ps1xml'],
  },
  library: {
    group: 'executable',
    extensions: ['dll', 'so', 'dylib', 'sys', 'drv', 'lib', 'a', 'ocx', 'tlb', 'olb', 'winmd', 'mui', 'pyd', 'node', 'wasm', 'exp', 'pdb', 'ax', 'cpl', 'efi', 'pri'],
  },
  firmware: {
    group: 'executable',
    extensions: ['bin', 'hex', 'ihex', 'ihx', 's19', 's28', 's37', 'srec', 'mot', 'elf', 'axf', 'out', 'dfu', 'uf2', 'dat', 'dmp', 'mdmp', 'pb', 'binarypb', 'rom', 'fw'],
  },
  font: {
    group: 'font',
    extensions: ['ttf', 'otf', 'ttc', 'otc', 'woff', 'woff2', 'fon', 'fnt', 'pfb', 'pfm', 'eot'],
  },
  model: {
    group: 'model',
    extensions: ['obj', 'fbx', 'blend', 'glb', 'gltf', 'ply', 'dae', '3ds', 'max', 'ma', 'mb', 'c4d', 'usd', 'usda', 'usdc', 'usdz', 'x3d', 'wrl', 'abc'],
  },
  print3d: {
    group: 'model',
    extensions: ['stl', '3mf', 'amf', 'gcode', 'gco', 'bgcode'],
  },
  cadPart: {
    group: 'model',
    extensions: ['sldprt', 'sldlfp', 'ipt', 'par', 'psm', 'prt', 'f3d', 'fcstd', 'scad', 'catpart'],
  },
  cadAssembly: {
    group: 'model',
    extensions: ['sldasm', 'iam', 'catproduct'],
  },
  cadDrawing: {
    group: 'model',
    extensions: ['slddrw', 'slddrt', 'sldblk', 'idw', 'dwg', 'dxf', 'dwf', 'dwfx', 'dft', 'drw', 'catdrawing'],
  },
  cadExchange: {
    group: 'model',
    extensions: ['step', 'stp', 'iges', 'igs', 'x_t', 'x_b', 'sat', 'jt', '3dxml', 'ifc'],
  },
  pcb: {
    group: 'model',
    extensions: ['kicad_pcb', 'kicad_sch', 'kicad_pro', 'kicad_sym', 'kicad_mod', 'brd', 'sch', 'gbr', 'ger', 'gtl', 'gbl', 'drl', 'pcbdoc', 'schdoc', 'prjpcb'],
  },
  ebook: {
    group: 'ebook',
    extensions: ['epub', 'mobi', 'azw', 'azw3', 'fb2', 'djvu', 'cbz', 'cbr', 'chm', 'hlp'],
  },
  certificate: {
    group: 'certificate',
    extensions: ['pem', 'crt', 'cer', 'der', 'key', 'p12', 'pfx', 'p7b', 'p7c', 'csr', 'pub', 'gpg', 'pgp', 'asc', 'sig', 'kdbx', 'keystore', 'jks', 'cat'],
    names: ['id_rsa', 'id_ed25519', 'id_ecdsa', 'authorized_keys', 'known_hosts'],
  },
  checksum: {
    group: 'certificate',
    extensions: ['md5', 'sha1', 'sha256', 'sha512', 'sfv', 'crc'],
  },
  torrent: {
    group: 'torrent',
    extensions: ['torrent'],
  },
  shortcut: {
    group: 'shortcut',
    extensions: ['lnk', 'desktop', 'url', 'webloc', 'library-ms', 'search-ms', 'customdestinations-ms', 'automaticdestinations-ms'],
  },
  log: {
    group: 'log',
    extensions: ['log', 'log1', 'log2', 'odl', 'etl', 'evtx', 'aodl', 'blf', 'trc', 'mf4', 'mdf4'],
  },
  backup: {
    group: 'other',
    extensions: ['bak', 'old', 'orig', 'backup', 'tmp', 'temp', 'swp', 'swo', 'part', 'crdownload', 'partial', 'cache', 'chk'],
  },
} satisfies Record<string, FileTypeDefinition>;

export type FileTypeId = keyof typeof FILE_TYPES;
