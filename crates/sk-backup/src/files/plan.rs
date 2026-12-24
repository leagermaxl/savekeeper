//! What the file phase writes and in which order (SPEC-10 §4.2, §4.3): the
//! selected file findings, the most important first, and who writes a file
//! that several of them cover.

use std::cmp::Ordering;
use std::collections::{BTreeSet, HashMap};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use globset::{GlobBuilder, GlobSet, GlobSetBuilder};
use sk_core::fs::{Exclusion, PathFilter};
use sk_core::model::{Category, Finding, FindingId, Target};
use sk_core::path::{eq_ci, starts_with_ci, PathSet};

use super::excludes::Filters;

/// Compiled globs of a `FileSet`, relative to its root. They match as in the
/// Measure phase (SPEC-03 §4.3): ignoring case, `*` does not cross `/`.
#[derive(Debug, Clone, Default)]
pub(crate) struct Globs {
    /// `None`: every file.
    pub include: Option<GlobSet>,
    /// `None`: nothing is excluded.
    pub exclude: Option<GlobSet>,
}

impl Globs {
    fn compile(include: &[String], exclude: &[String]) -> Result<Self, globset::Error> {
        Ok(Self {
            include: glob_set(include)?,
            exclude: glob_set(exclude)?,
        })
    }

    /// Whether a walk with these globs reaches the `/`-separated relative path
    /// `rel` and the finding saves it as `what`: an excluded folder is not
    /// entered, so `exclude` applies to the parents too.
    fn selects(&self, rel: &str, what: Saved) -> bool {
        let excluded = self.exclude.as_ref().is_some_and(|g| {
            rel.match_indices('/')
                .map(|(i, _)| &rel[..i])
                .chain(std::iter::once(rel))
                .any(|prefix| g.is_match(prefix))
        });
        !excluded
            && self.include.as_ref().is_none_or(|g| match what {
                Saved::File => g.is_match(rel),
                Saved::FolderLink => true,
                Saved::EmptyFolder => false,
            })
    }

    fn is_empty(&self) -> bool {
        self.include.is_none() && self.exclude.is_none()
    }
}

fn glob_set(globs: &[String]) -> Result<Option<GlobSet>, globset::Error> {
    if globs.is_empty() {
        return Ok(None);
    }
    let mut builder = GlobSetBuilder::new();
    for glob in globs {
        builder.add(
            GlobBuilder::new(glob)
                .case_insensitive(true)
                .literal_separator(true)
                .build()?,
        );
    }
    builder.build().map(Some)
}

/// What an entry is saved as; it decides how `include` applies (§4.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Saved {
    /// A file or a link to a file: `include` applies.
    File,
    /// A link to a folder: always recorded.
    FolderLink,
    /// An empty folder: recorded only by findings without `include`.
    EmptyFolder,
}

/// What an item of the plan reads.
#[derive(Debug)]
pub(crate) enum ItemKind {
    /// `Target::File`.
    File,
    /// `Target::FileSet`; the error text if its globs do not compile.
    Set(Result<Globs, String>),
}

/// One selected `FileSet` or `File` finding.
#[derive(Debug)]
pub(crate) struct Item<'a> {
    /// The finding.
    pub finding: &'a Finding,
    /// Absolute root or file path.
    pub root: &'a Path,
    /// Folder or file.
    pub kind: ItemKind,
    /// Its walk uses the name exclusions only ([`Filters::explicit_root`]).
    pub explicit_root: bool,
}

impl Item<'_> {
    /// Whether the target of this finding, taken alone, names the entry at
    /// `path`; global exclusions are checked by [`Rivals`].
    fn selects(&self, path: &Path, what: Saved) -> bool {
        match &self.kind {
            ItemKind::File => what != Saved::EmptyFolder && eq_ci(path, self.root),
            ItemKind::Set(Err(_)) => false,
            ItemKind::Set(Ok(globs)) => {
                let rel = names_joined(path.components().skip(self.root.components().count()));
                // The root itself is not an entry of the set.
                !rel.is_empty() && globs.selects(&rel, what)
            }
        }
    }

    /// Whether everything below the root is saved, without globs.
    fn takes_all(&self) -> bool {
        matches!(&self.kind, ItemKind::Set(Ok(globs)) if globs.is_empty())
    }

    fn has_include(&self) -> bool {
        matches!(&self.kind, ItemKind::Set(Ok(globs)) if globs.include.is_some())
    }
}

/// Whether the walk of a rival with `filter` skips `path`, an entry that the
/// walk of the finding with the filter `own` has reached.
///
/// Conditions on siblings and children are not resolved here: the same
/// condition did not exclude the entry in the walk of the finding, another one
/// counts as an exclusion. At worst a file is saved twice, never lost.
fn skips(filter: &dyn PathFilter, own: &dyn PathFilter, root: &Path, path: &Path) -> bool {
    path.ancestors()
        .take_while(|p| !eq_ci(p, root))
        .enumerate()
        .any(|(up, p)| {
            let name = p.file_name().unwrap_or(p.as_os_str());
            // Files and folder links have no entries below: only `up > 0` is
            // surely a folder, so the entry itself is asked both ways.
            [true, false]
                .into_iter()
                .filter(|&is_dir| is_dir || up == 0)
                .any(|is_dir| match filter.check(p, name, is_dir) {
                    Exclusion::Keep => false,
                    Exclusion::Exclude => true,
                    condition => own.check(p, name, is_dir) != condition,
                })
        })
}

/// Relative path as the `/`-separated string the globs match.
pub(crate) fn rel_string(rel: &Path) -> String {
    names_joined(rel.components())
}

fn names_joined<'a>(components: impl Iterator<Item = Component<'a>>) -> String {
    let mut out = String::new();
    for component in components {
        if !out.is_empty() {
            out.push('/');
        }
        out.push_str(&component.as_os_str().to_string_lossy());
    }
    out
}

/// Selected file findings in write order.
#[derive(Debug)]
pub(crate) struct Plan<'a> {
    filters: Filters<'a>,
    /// The findings: by category (SPEC-09 §4.8), then by score, highest first;
    /// ties keep the order of the report.
    pub items: Vec<Item<'a>>,
    roots: PathSet,
    /// Items by root, the key as stored in `roots`.
    by_root: HashMap<PathBuf, Vec<usize>>,
}

impl<'a> Plan<'a> {
    /// Plan for the findings of a report whose ids are in `selection`;
    /// `Registry` and `SystemExport` findings belong to other phases.
    pub fn new(
        findings: &'a [Finding],
        selection: &BTreeSet<FindingId>,
        filters: Filters<'a>,
    ) -> Self {
        let mut items: Vec<Item<'a>> = findings
            .iter()
            .filter(|f| selection.contains(&f.id))
            .filter_map(|finding| match &finding.target {
                Target::File { resolved, .. } => Some(Item {
                    finding,
                    root: resolved,
                    kind: ItemKind::File,
                    explicit_root: false,
                }),
                Target::FileSet {
                    resolved,
                    include,
                    exclude,
                    ..
                } => Some(Item {
                    finding,
                    root: resolved,
                    kind: ItemKind::Set(
                        Globs::compile(include, exclude).map_err(|e| e.to_string()),
                    ),
                    explicit_root: filters.explicit_root(resolved),
                }),
                Target::Registry { .. } | Target::SystemExport { .. } => None,
            })
            .collect();
        items.sort_by(|a, b| by_importance(a.finding, b.finding));

        let mut roots = PathSet::new();
        let mut by_root: HashMap<PathBuf, Vec<usize>> = HashMap::new();
        for (index, item) in items.iter().enumerate() {
            if roots.insert(item.root) {
                by_root.insert(item.root.to_path_buf(), vec![index]);
            } else if let Some((_, group)) =
                by_root.iter_mut().find(|(root, _)| eq_ci(root, item.root))
            {
                group.push(index);
            }
        }
        Self {
            filters,
            items,
            roots,
            by_root,
        }
    }

    /// The findings that save files of item `index` in its place (§4.2: a file
    /// covered by several findings is written once, into the most specific one).
    pub fn rivals(&self, index: usize) -> Rivals<'_, 'a> {
        let item = &self.items[index];
        let mut rivals = Rivals {
            roots: PathSet::new(),
            items: Vec::new(),
            filters: self.filters,
            explicit_root: item.explicit_root,
        };
        if matches!(item.kind, ItemKind::Set(_)) {
            for root in self.roots.descendants(item.root) {
                for other in self.by_root.get(root).into_iter().flatten() {
                    rivals.add(&self.items[*other]);
                }
            }
        }
        // The same root: a finding with `include` is more specific than one
        // without, else the earlier one wins.
        let same_root = self.by_root.values().find(|group| group.contains(&index));
        for &other in same_root.into_iter().flatten() {
            let rival = &self.items[other];
            let wins = match (rival.has_include(), item.has_include()) {
                (true, false) => true,
                (false, true) => false,
                _ => other < index,
            };
            if other != index && wins {
                rivals.add(rival);
            }
        }
        rivals
    }
}

/// More specific findings under the root of an item.
#[derive(Debug)]
pub(crate) struct Rivals<'p, 'a> {
    roots: PathSet,
    items: Vec<&'p Item<'a>>,
    filters: Filters<'a>,
    /// `explicit_root` of the finding itself.
    explicit_root: bool,
}

impl<'p, 'a> Rivals<'p, 'a> {
    fn add(&mut self, item: &'p Item<'a>) {
        self.roots.insert(item.root);
        self.items.push(item);
    }

    /// Whether a rival really writes the entry at `path`, which the walk of
    /// the finding has reached: its target names it and its own walk does not
    /// exclude it.
    pub fn save(&self, path: &Path, what: Saved) -> bool {
        self.roots.covers(path)
            && self.items.iter().any(|item| {
                starts_with_ci(path, item.root)
                    && item.selects(path, what)
                    && !self.excluded(item, path)
            })
    }

    fn excluded(&self, item: &Item<'_>, path: &Path) -> bool {
        // With the same filter both walks decide the same.
        matches!(item.kind, ItemKind::Set(_))
            && item.explicit_root != self.explicit_root
            && skips(
                self.filter(item.explicit_root),
                self.filter(self.explicit_root),
                item.root,
                path,
            )
    }

    fn filter(&self, explicit_root: bool) -> &dyn PathFilter {
        Arc::as_ref(self.filters.of(explicit_root))
    }

    /// Whether the folder `path` is the root of a rival that saves all of it,
    /// so the folder need not be walked again. With different filters it may
    /// skip something, so every file is then asked about.
    pub fn save_tree(&self, path: &Path) -> bool {
        self.roots.contains(path)
            && self.items.iter().any(|item| {
                item.takes_all()
                    && item.explicit_root == self.explicit_root
                    && eq_ci(path, item.root)
            })
    }
}

/// Write order of findings (§4.3): by category (SPEC-09 §4.8), then by score,
/// highest first.
pub(crate) fn by_importance(a: &Finding, b: &Finding) -> Ordering {
    category_rank(a.category)
        .cmp(&category_rank(b.category))
        .then_with(|| score(b).total_cmp(&score(a)))
}

fn score(finding: &Finding) -> f32 {
    finding.score.as_ref().map_or(0.0, |s| s.value)
}

/// Position of a category in the order of SPEC-09 §4.8 (important first).
fn category_rank(category: Category) -> u8 {
    match category {
        Category::Credentials => 0,
        Category::GameSave => 1,
        Category::UserFiles => 2,
        Category::DevEnvironment => 3,
        Category::AppData => 4,
        Category::AppConfig => 5,
        Category::GameConfig => 6,
        Category::SystemSettings => 7,
        Category::Unknown => 8,
        Category::Reinstallable => 9,
        Category::Cache => 10,
    }
}
