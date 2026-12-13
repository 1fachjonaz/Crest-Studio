use crate::error::{CoreError, Result};
use crate::source::{Source, SourceId, SourceKind};
use crate::transform::Transform;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SceneId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ItemId(pub u64);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ItemKind {
    Source { source: SourceId },
    Group { name: String, children: Vec<Item> },
}

/// One entry in a scene: a placed source or a group of items.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub id: ItemId,
    pub kind: ItemKind,
    #[serde(default)]
    pub transform: Transform,
    pub visible: bool,
    #[serde(default)]
    pub locked: bool,
}

impl Item {
    pub fn source(&self) -> Option<SourceId> {
        match self.kind {
            ItemKind::Source { source } => Some(source),
            ItemKind::Group { .. } => None,
        }
    }
}

/// A scene. `items[0]` is drawn first (bottom), the last item is on top.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Scene {
    pub id: SceneId,
    pub name: String,
    pub items: Vec<Item>,
}

/// Everything a user sees in the scene and source panels; saved as one file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SceneCollection {
    pub name: String,
    next_id: u64,
    sources: Vec<Source>,
    scenes: Vec<Scene>,
    active_scene: SceneId,
}

fn clean_name(name: &str) -> Result<String> {
    let n = name.trim();
    if n.is_empty() {
        Err(CoreError::EmptyName)
    } else {
        Ok(n.to_owned())
    }
}

fn same_name(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

fn find_item(items: &[Item], id: ItemId) -> Option<&Item> {
    for it in items {
        if it.id == id {
            return Some(it);
        }
        if let ItemKind::Group { children, .. } = &it.kind {
            if let Some(f) = find_item(children, id) {
                return Some(f);
            }
        }
    }
    None
}

fn find_item_mut(items: &mut [Item], id: ItemId) -> Option<&mut Item> {
    for it in items {
        if it.id == id {
            return Some(it);
        }
        if let ItemKind::Group { children, .. } = &mut it.kind {
            if let Some(f) = find_item_mut(children, id) {
                return Some(f);
            }
        }
    }
    None
}

/// The sibling list that directly contains `id`, plus its index in it.
fn find_parent_list_mut(items: &mut Vec<Item>, id: ItemId) -> Option<(&mut Vec<Item>, usize)> {
    if let Some(i) = items.iter().position(|it| it.id == id) {
        return Some((items, i));
    }
    for it in items.iter_mut() {
        if let ItemKind::Group { children, .. } = &mut it.kind {
            if let Some(r) = find_parent_list_mut(children, id) {
                return Some(r);
            }
        }
    }
    None
}

fn retain_items(items: &mut Vec<Item>, keep: &impl Fn(&Item) -> bool) {
    items.retain(keep);
    for it in items.iter_mut() {
        if let ItemKind::Group { children, .. } = &mut it.kind {
            retain_items(children, keep);
        }
    }
}

fn any_item(items: &[Item], pred: &impl Fn(&Item) -> bool) -> bool {
    items.iter().any(|it| {
        pred(it) || matches!(&it.kind, ItemKind::Group { children, .. } if any_item(children, pred))
    })
}

impl SceneCollection {
    /// A new collection containing one empty scene.
    pub fn new(name: &str, first_scene: &str) -> Result<Self> {
        let mut c = SceneCollection {
            name: clean_name(name)?,
            next_id: 1,
            sources: Vec::new(),
            scenes: Vec::new(),
            active_scene: SceneId(0),
        };
        let id = c.add_scene(first_scene)?;
        c.active_scene = id;
        Ok(c)
    }

    fn alloc(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    // ---------- scenes ----------

    pub fn scenes(&self) -> &[Scene] {
        &self.scenes
    }

    pub fn scene(&self, id: SceneId) -> Result<&Scene> {
        self.scenes
            .iter()
            .find(|s| s.id == id)
            .ok_or(CoreError::NotFound {
                kind: "scene",
                id: id.0,
            })
    }

    fn scene_mut(&mut self, id: SceneId) -> Result<&mut Scene> {
        self.scenes
            .iter_mut()
            .find(|s| s.id == id)
            .ok_or(CoreError::NotFound {
                kind: "scene",
                id: id.0,
            })
    }

    pub fn active_scene(&self) -> SceneId {
        self.active_scene
    }

    pub fn set_active_scene(&mut self, id: SceneId) -> Result<()> {
        self.scene(id)?;
        self.active_scene = id;
        Ok(())
    }

    fn check_scene_name(&self, name: &str, except: Option<SceneId>) -> Result<()> {
        if self
            .scenes
            .iter()
            .any(|s| Some(s.id) != except && same_name(&s.name, name))
        {
            return Err(CoreError::DuplicateName {
                kind: "scene",
                name: name.to_owned(),
            });
        }
        Ok(())
    }

    pub fn add_scene(&mut self, name: &str) -> Result<SceneId> {
        let name = clean_name(name)?;
        self.check_scene_name(&name, None)?;
        let id = SceneId(self.alloc());
        self.scenes.push(Scene {
            id,
            name,
            items: Vec::new(),
        });
        Ok(id)
    }

    pub fn rename_scene(&mut self, id: SceneId, name: &str) -> Result<()> {
        let name = clean_name(name)?;
        self.check_scene_name(&name, Some(id))?;
        self.scene_mut(id)?.name = name;
        Ok(())
    }

    /// Removes a scene. If it was active, the neighbouring scene becomes active.
    pub fn remove_scene(&mut self, id: SceneId) -> Result<()> {
        if self.scenes.len() == 1 {
            self.scene(id)?;
            return Err(CoreError::LastScene);
        }
        let idx = self
            .scenes
            .iter()
            .position(|s| s.id == id)
            .ok_or(CoreError::NotFound {
                kind: "scene",
                id: id.0,
            })?;
        self.scenes.remove(idx);
        if self.active_scene == id {
            self.active_scene = self.scenes[idx.min(self.scenes.len() - 1)].id;
        }
        Ok(())
    }

    /// Moves a scene to `index` in the scene list (clamped).
    pub fn move_scene(&mut self, id: SceneId, index: usize) -> Result<()> {
        let from = self
            .scenes
            .iter()
            .position(|s| s.id == id)
            .ok_or(CoreError::NotFound {
                kind: "scene",
                id: id.0,
            })?;
        let s = self.scenes.remove(from);
        let to = index.min(self.scenes.len());
        self.scenes.insert(to, s);
        Ok(())
    }

    /// Copies a scene. Items get new ids but keep referencing the same
    /// sources, so a webcam is still opened only once.
    pub fn duplicate_scene(&mut self, id: SceneId, new_name: &str) -> Result<SceneId> {
        let name = clean_name(new_name)?;
        self.check_scene_name(&name, None)?;
        let mut items = self.scene(id)?.items.clone();
        fn renumber(items: &mut [Item], c: &mut SceneCollection) {
            for it in items {
                it.id = ItemId(c.alloc());
                if let ItemKind::Group { children, .. } = &mut it.kind {
                    renumber(children, c);
                }
            }
        }
        renumber(&mut items, self);
        let new_id = SceneId(self.alloc());
        let pos = self
            .scenes
            .iter()
            .position(|s| s.id == id)
            .unwrap_or(self.scenes.len() - 1);
        self.scenes.insert(
            pos + 1,
            Scene {
                id: new_id,
                name,
                items,
            },
        );
        Ok(new_id)
    }

    // ---------- sources ----------

    pub fn sources(&self) -> &[Source] {
        &self.sources
    }

    pub fn source(&self, id: SourceId) -> Result<&Source> {
        self.sources
            .iter()
            .find(|s| s.id == id)
            .ok_or(CoreError::NotFound {
                kind: "source",
                id: id.0,
            })
    }

    pub fn source_mut(&mut self, id: SourceId) -> Result<&mut Source> {
        self.sources
            .iter_mut()
            .find(|s| s.id == id)
            .ok_or(CoreError::NotFound {
                kind: "source",
                id: id.0,
            })
    }

    fn check_source_name(&self, name: &str, except: Option<SourceId>) -> Result<()> {
        if self
            .sources
            .iter()
            .any(|s| Some(s.id) != except && same_name(&s.name, name))
        {
            return Err(CoreError::DuplicateName {
                kind: "source",
                name: name.to_owned(),
            });
        }
        Ok(())
    }

    pub fn add_source(&mut self, name: &str, kind: SourceKind) -> Result<SourceId> {
        let name = clean_name(name)?;
        self.check_source_name(&name, None)?;
        let id = SourceId(self.alloc());
        self.sources.push(Source {
            id,
            name,
            kind,
            volume: 1.0,
            muted: false,
            tracks: 1,
        });
        Ok(id)
    }

    pub fn rename_source(&mut self, id: SourceId, name: &str) -> Result<()> {
        let name = clean_name(name)?;
        self.check_source_name(&name, Some(id))?;
        self.source_mut(id)?.name = name;
        Ok(())
    }

    /// Deletes a source and every item that shows it, in all scenes.
    pub fn remove_source(&mut self, id: SourceId) -> Result<()> {
        let idx = self
            .sources
            .iter()
            .position(|s| s.id == id)
            .ok_or(CoreError::NotFound {
                kind: "source",
                id: id.0,
            })?;
        self.sources.remove(idx);
        let keep = |it: &Item| it.source() != Some(id);
        for sc in &mut self.scenes {
            retain_items(&mut sc.items, &keep);
        }
        Ok(())
    }

    /// Number of scenes that show this source at least once.
    pub fn scenes_using(&self, id: SourceId) -> usize {
        let pred = |it: &Item| it.source() == Some(id);
        self.scenes
            .iter()
            .filter(|s| any_item(&s.items, &pred))
            .count()
    }

    // ---------- items ----------

    /// Places a source on top of a scene.
    pub fn add_item(&mut self, scene: SceneId, source: SourceId) -> Result<ItemId> {
        self.source(source)?;
        self.scene(scene)?;
        let id = ItemId(self.alloc());
        self.scene_mut(scene)?.items.push(Item {
            id,
            kind: ItemKind::Source { source },
            transform: Transform::default(),
            visible: true,
            locked: false,
        });
        Ok(id)
    }

    pub fn item(&self, scene: SceneId, id: ItemId) -> Result<&Item> {
        find_item(&self.scene(scene)?.items, id).ok_or(CoreError::NotFound {
            kind: "item",
            id: id.0,
        })
    }

    pub fn item_mut(&mut self, scene: SceneId, id: ItemId) -> Result<&mut Item> {
        find_item_mut(&mut self.scene_mut(scene)?.items, id).ok_or(CoreError::NotFound {
            kind: "item",
            id: id.0,
        })
    }

    /// Removes an item (a group is removed with its children). The source
    /// itself stays in the collection.
    pub fn remove_item(&mut self, scene: SceneId, id: ItemId) -> Result<()> {
        let sc = self.scene_mut(scene)?;
        let (list, i) = find_parent_list_mut(&mut sc.items, id).ok_or(CoreError::NotFound {
            kind: "item",
            id: id.0,
        })?;
        list.remove(i);
        Ok(())
    }

    pub fn set_item_visible(&mut self, scene: SceneId, id: ItemId, visible: bool) -> Result<()> {
        self.item_mut(scene, id)?.visible = visible;
        Ok(())
    }

    /// Moves an item up (`delta > 0`, towards the top) or down within its
    /// own list. Clamped at the ends.
    pub fn move_item(&mut self, scene: SceneId, id: ItemId, delta: isize) -> Result<()> {
        let sc = self.scene_mut(scene)?;
        let (list, i) = find_parent_list_mut(&mut sc.items, id).ok_or(CoreError::NotFound {
            kind: "item",
            id: id.0,
        })?;
        let to = (i as isize + delta).clamp(0, list.len() as isize - 1) as usize;
        let it = list.remove(i);
        list.insert(to, it);
        Ok(())
    }

    /// Puts sibling items into a new group. The group takes the place of the
    /// top-most selected item; the children keep their relative order.
    pub fn group_items(&mut self, scene: SceneId, ids: &[ItemId], name: &str) -> Result<ItemId> {
        let name = clean_name(name)?;
        let first = *ids
            .first()
            .ok_or_else(|| CoreError::Invalid("no items selected".into()))?;
        let group_id = ItemId(self.alloc());
        let sc = self.scene_mut(scene)?;
        let (list, _) = find_parent_list_mut(&mut sc.items, first).ok_or(CoreError::NotFound {
            kind: "item",
            id: first.0,
        })?;
        let mut positions = Vec::with_capacity(ids.len());
        for id in ids {
            let p = list.iter().position(|it| it.id == *id).ok_or_else(|| {
                CoreError::Invalid("only items in the same list can be grouped".into())
            })?;
            positions.push(p);
        }
        positions.sort_unstable();
        positions.dedup();
        let top = *positions.last().unwrap();
        let mut children = Vec::with_capacity(positions.len());
        for &p in positions.iter().rev() {
            children.push(list.remove(p));
        }
        children.reverse();
        let insert_at = top + 1 - positions.len();
        list.insert(
            insert_at,
            Item {
                id: group_id,
                kind: ItemKind::Group { name, children },
                transform: Transform::default(),
                visible: true,
                locked: false,
            },
        );
        Ok(group_id)
    }

    /// Dissolves a group; its children take its place.
    pub fn ungroup(&mut self, scene: SceneId, group: ItemId) -> Result<()> {
        let sc = self.scene_mut(scene)?;
        let (list, i) = find_parent_list_mut(&mut sc.items, group).ok_or(CoreError::NotFound {
            kind: "item",
            id: group.0,
        })?;
        if !matches!(list[i].kind, ItemKind::Group { .. }) {
            return Err(CoreError::Invalid("item is not a group".into()));
        }
        let g = list.remove(i);
        if let ItemKind::Group { children, .. } = g.kind {
            for (k, c) in children.into_iter().enumerate() {
                list.insert(i + k, c);
            }
        }
        Ok(())
    }

    /// Calls `f` for every item that would be drawn, bottom to top. Hidden
    /// groups hide their children. `ancestors` lists the enclosing groups,
    /// outermost first, so the renderer can compose their transforms.
    pub fn visit_visible<'a>(
        &'a self,
        scene: SceneId,
        mut f: impl FnMut(&'a Item, &[&'a Item]),
    ) -> Result<()> {
        fn walk<'a>(
            items: &'a [Item],
            stack: &mut Vec<&'a Item>,
            f: &mut impl FnMut(&'a Item, &[&'a Item]),
        ) {
            for it in items.iter().filter(|it| it.visible) {
                match &it.kind {
                    ItemKind::Source { .. } => f(it, stack),
                    ItemKind::Group { children, .. } => {
                        stack.push(it);
                        walk(children, stack, f);
                        stack.pop();
                    }
                }
            }
        }
        let mut stack = Vec::new();
        walk(&self.scene(scene)?.items, &mut stack, &mut f);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::Rgba;

    fn text() -> SourceKind {
        SourceKind::Text {
            text: "hi".into(),
            font: "Inter".into(),
            size_px: 32,
            color: Rgba(255, 255, 255, 255),
        }
    }

    fn coll() -> SceneCollection {
        SceneCollection::new("Main", "Szene 1").unwrap()
    }

    #[test]
    fn scene_names_are_unique_and_trimmed() {
        let mut c = coll();
        assert!(matches!(
            c.add_scene("  szene 1 "),
            Err(CoreError::DuplicateName { .. })
        ));
        assert!(matches!(c.add_scene("   "), Err(CoreError::EmptyName)));
        let id = c.add_scene("  Pause ").unwrap();
        assert_eq!(c.scene(id).unwrap().name, "Pause");
        c.rename_scene(id, "PAUSE").unwrap(); // renaming to itself (other case) is fine
    }

    #[test]
    fn last_scene_cannot_be_removed_and_active_moves() {
        let mut c = coll();
        let first = c.active_scene();
        assert!(matches!(c.remove_scene(first), Err(CoreError::LastScene)));
        let b = c.add_scene("B").unwrap();
        c.set_active_scene(b).unwrap();
        c.remove_scene(b).unwrap();
        assert_eq!(c.active_scene(), first);
    }

    #[test]
    fn duplicate_gets_new_item_ids_but_same_sources() {
        let mut c = coll();
        let s = c.active_scene();
        let src = c.add_source("Cam", text()).unwrap();
        let a = c.add_item(s, src).unwrap();
        let b = c.add_item(s, src).unwrap();
        c.group_items(s, &[a, b], "G").unwrap();
        let d = c.duplicate_scene(s, "Kopie").unwrap();
        let orig: Vec<_> = c.scene(s).unwrap().items.iter().map(|i| i.id).collect();
        let dup = &c.scene(d).unwrap().items;
        assert_eq!(dup.len(), 1);
        assert!(!orig.contains(&dup[0].id));
        let ItemKind::Group { children, .. } = &dup[0].kind else {
            panic!()
        };
        assert!(children
            .iter()
            .all(|ch| ch.id != a && ch.id != b && ch.source() == Some(src)));
        assert_eq!(c.scenes_using(src), 2);
        // duplicate sits right after the original
        assert_eq!(c.scenes()[1].id, d);
    }

    #[test]
    fn removing_a_source_removes_its_items_everywhere() {
        let mut c = coll();
        let s1 = c.active_scene();
        let s2 = c.add_scene("Zwei").unwrap();
        let src = c.add_source("Bild", text()).unwrap();
        let other = c.add_source("Other", text()).unwrap();
        let i1 = c.add_item(s1, src).unwrap();
        let i2 = c.add_item(s1, other).unwrap();
        c.group_items(s1, &[i1, i2], "G").unwrap();
        c.add_item(s2, src).unwrap();
        c.remove_source(src).unwrap();
        assert_eq!(c.scenes_using(src), 0);
        assert!(c.scene(s2).unwrap().items.is_empty());
        assert!(c.item(s1, i2).is_ok());
    }

    #[test]
    fn grouping_keeps_order_and_position() {
        let mut c = coll();
        let s = c.active_scene();
        let src = c.add_source("T", text()).unwrap();
        let ids: Vec<_> = (0..4).map(|_| c.add_item(s, src).unwrap()).collect();
        // group items 1 and 3 (selected out of order)
        let g = c.group_items(s, &[ids[3], ids[1]], "G").unwrap();
        let top: Vec<_> = c.scene(s).unwrap().items.iter().map(|i| i.id).collect();
        assert_eq!(top, vec![ids[0], ids[2], g]);
        let ItemKind::Group { children, .. } = &c.item(s, g).unwrap().kind else {
            panic!()
        };
        assert_eq!(
            children.iter().map(|i| i.id).collect::<Vec<_>>(),
            vec![ids[1], ids[3]]
        );
        c.ungroup(s, g).unwrap();
        let top: Vec<_> = c.scene(s).unwrap().items.iter().map(|i| i.id).collect();
        assert_eq!(top, vec![ids[0], ids[2], ids[1], ids[3]]);
    }

    #[test]
    fn move_item_clamps() {
        let mut c = coll();
        let s = c.active_scene();
        let src = c.add_source("T", text()).unwrap();
        let a = c.add_item(s, src).unwrap();
        let b = c.add_item(s, src).unwrap();
        c.move_item(s, a, 10).unwrap();
        let ids: Vec<_> = c.scene(s).unwrap().items.iter().map(|i| i.id).collect();
        assert_eq!(ids, vec![b, a]);
        c.move_item(s, a, -10).unwrap();
        let ids: Vec<_> = c.scene(s).unwrap().items.iter().map(|i| i.id).collect();
        assert_eq!(ids, vec![a, b]);
    }

    #[test]
    fn hidden_groups_hide_children() {
        let mut c = coll();
        let s = c.active_scene();
        let src = c.add_source("T", text()).unwrap();
        let a = c.add_item(s, src).unwrap();
        let b = c.add_item(s, src).unwrap();
        let top = c.add_item(s, src).unwrap();
        let g = c.group_items(s, &[a, b], "G").unwrap();
        c.set_item_visible(s, b, false).unwrap();
        let mut seen = vec![];
        c.visit_visible(s, |it, anc| seen.push((it.id, anc.len())))
            .unwrap();
        assert_eq!(seen, vec![(a, 1), (top, 0)]);
        c.set_item_visible(s, g, false).unwrap();
        seen.clear();
        c.visit_visible(s, |it, _| seen.push((it.id, 0))).unwrap();
        assert_eq!(seen, vec![(top, 0)]);
    }
}
