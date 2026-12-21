# Fork-only feature slices

One capability per directory. Scanning, row conversion and slice-local tests stay here;
upstream Krokiet files only receive the small `// fork: <name>` registration seams listed in
the feature README. A slice must be deletable as a whole.
