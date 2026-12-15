# ADR 0086: a project's identity, projects from templates, pretrained models fetched on purpose

Status: accepted (M9.25)

## Context

A project was a folder and nothing more: its name was that of the folder, nothing said
what it was for or what it was made from, and a new project was made by hand. The
optional pretrained models (`fixtures/pretrained/manifest.json`) were described in the
window, but only a script fetched them.

## Alternatives

- **A manifest that lists the files of the project**: a second truth beside the folder,
  out of date as soon as a file is copied in. The index is made from the files
  ([projects.md](../projects.md)).
- **The identity in the window's memory** (local storage): not shared, not in version
  control, lost with the profile.
- **Templates of their own format**: a second way to describe what an example already
  describes, with files, licence and the file to open first.
- **A network library for downloads** (an HTTP client with TLS): a large dependency for
  something done rarely and on purpose; `curl` is installed with Windows 10 and later,
  macOS and the usual Linux distributions, as `git` is asked as it is installed
  (ADR 0083).

## Decision

- `openvision.project.json` at the root: `format`, `format_version` (1), `name`,
  `description`, `created`, `template`. Nothing of a machine or a window. A newer
  version is refused and not overwritten. Written whole with `write_replacing`. The
  index leaves it out: it is the project's title.
- Opening a folder writes nothing into it: the project is called after its folder until a person names it, which creates the file;
  `ov` and agents only read unless they call `project_describe`.
- A template is an example of the learning content that brings all its files along,
  or the empty project. `project_create` copies the files into a new or empty folder
  and names the template in the identity; nothing is left when it fails.
- `downloads` lists the pretrained models with licence, source, size and SHA-256 of
  every file; `download` needs the licence that was shown, checks size and SHA-256 of
  every file before it is kept, deletes and refuses what differs, and checks an
  unpacked model against `model_sha256`. Through the installed `curl` (https, http) and
  `tar`; `file://` directly. MCP refuses `download` (`person-required`).

## Consequences

- A project can be renamed and described without renaming its folder, and says what it
  was made from.
- Opening a folder in the window writes one small file into it.
- Fetching needs `curl` on the path; without it `no-downloader` says so.
- Files are hashed in memory; the largest model of the manifest (about 180 MB) fits.

## Open questions

- Solutions of several projects (specification section 9) do not exist yet.
- Further identity fields of the specification (default workflow, required extensions,
  compatibility) are not in format version 1; what the workflows require is in each
  workflow's `requires`.
