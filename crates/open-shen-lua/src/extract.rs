use std::fmt::Display;
use std::sync::Arc;

use mlua::{FromLua, Table, Value};
use open_shen_types::{Vec2, Vec3};

use crate::error::LuaError;

/// A Lua table read into Rust, errors naming the chunk and a field path like `gadgets[3].pos`.
pub struct TableReader {
    table: Table,
    chunk: Arc<str>,
    field: String,
}

impl TableReader {
    pub(crate) fn root(table: Table, chunk: &str) -> Self {
        Self {
            table,
            chunk: chunk.into(),
            field: String::new(),
        }
    }

    pub fn req<T: FromLua>(&self, key: &str) -> Result<T, LuaError> {
        self.opt(key)?.ok_or_else(|| self.error(key, "missing"))
    }

    pub fn opt<T: FromLua>(&self, key: &str) -> Result<Option<T>, LuaError> {
        self.table
            .raw_get::<Option<T>>(key)
            .map_err(|cause| self.error(key, cause))
    }

    /// Absent is false.
    pub fn flag(&self, key: &str) -> Result<bool, LuaError> {
        Ok(self.opt(key)?.unwrap_or(false))
    }

    /// Absent axes are 0.
    pub fn vec3(&self, key: &str) -> Result<Vec3, LuaError> {
        self.child(key)?
            .ok_or_else(|| self.error(key, "missing"))?
            .as_vec3()
    }

    pub fn child(&self, key: &str) -> Result<Option<TableReader>, LuaError> {
        Ok(self.opt::<Table>(key)?.map(|table| Self {
            table,
            chunk: self.chunk.clone(),
            field: self.field_path(key),
        }))
    }

    /// Array part, in order; absent is empty.
    pub fn list(&self, key: &str) -> Result<Vec<TableReader>, LuaError> {
        let Some(array) = self.child(key)? else {
            return Ok(Vec::new());
        };
        let mut items = Vec::new();
        for index in 1..=array.table.raw_len() {
            let table = array
                .table
                .raw_get::<Table>(index)
                .map_err(|cause| array.error_at(&array.item_path(index), cause))?;
            items.push(Self {
                table,
                chunk: self.chunk.clone(),
                field: array.item_path(index),
            });
        }
        Ok(items)
    }

    /// Every entry, integer keys then string keys: `[94009] = {..}` and `variables[name] = v`.
    pub fn members(&self, key: &str) -> Result<Vec<TableReader>, LuaError> {
        Ok(self
            .keyed(key)?
            .into_iter()
            .map(|(_, entry)| entry)
            .collect())
    }

    /// `{ [1] = {..}, [3] = {..} }` with its keys; a key that is not a `u32` fails the read.
    pub(crate) fn numbered(&self, key: &str) -> Result<Vec<(u32, TableReader)>, LuaError> {
        let mut numbered = Vec::new();
        for (key, entry) in self.keyed(key)? {
            let MemberKey::Index(index) = key else {
                return Err(entry.error_at(&entry.field, "expected a number key"));
            };
            let index =
                u32::try_from(index).map_err(|cause| entry.error_at(&entry.field, cause))?;
            numbered.push((index, entry));
        }
        Ok(numbered)
    }

    /// `{ ["06Walk01"] = {..}, Q10101 = {..} }` with its keys; a number key fails the read.
    pub fn named(&self, key: &str) -> Result<Vec<(String, TableReader)>, LuaError> {
        let mut named = Vec::new();
        for (key, entry) in self.keyed(key)? {
            let MemberKey::Name(name) = key else {
                return Err(entry.error_at(&entry.field, "expected a name key"));
            };
            named.push((name, entry));
        }

        Ok(named)
    }

    fn keyed(&self, key: &str) -> Result<Vec<(MemberKey, TableReader)>, LuaError> {
        let Some(map) = self.child(key)? else {
            return Ok(Vec::new());
        };
        let mut entries = Vec::new();
        for pair in map.table.pairs::<Value, Value>() {
            let (key, value) = pair.map_err(|cause| map.error_at(&map.field, cause))?;
            let key = match key {
                Value::Integer(index) => MemberKey::Index(index),
                Value::String(name) => MemberKey::Name(name.to_string_lossy()),
                other => {
                    let message = format!("unexpected {} key {other:?}", other.type_name());
                    return Err(map.error_at(&map.field, message));
                }
            };
            let field = match &key {
                MemberKey::Index(index) => format!("{}[{index}]", map.field),
                MemberKey::Name(name) => format!("{}[\"{name}\"]", map.field),
            };
            let Value::Table(table) = value else {
                let message = format!("expected a table, got {}", value.type_name());
                return Err(map.error_at(&field, message));
            };
            entries.push((key, table, field));
        }
        entries.sort_unstable_by(|left, right| left.0.cmp(&right.0));
        Ok(entries
            .into_iter()
            .map(|(key, table, field)| {
                let entry = Self {
                    table,
                    chunk: self.chunk.clone(),
                    field,
                };
                (key, entry)
            })
            .collect())
    }

    /// Absent is empty.
    pub fn ids<T: From<u32>>(&self, key: &str) -> Result<Vec<T>, LuaError> {
        Ok(self.array::<u32>(key)?.into_iter().map(T::from).collect())
    }

    /// Array part, in order; absent is empty.
    pub fn array<T: FromLua>(&self, key: &str) -> Result<Vec<T>, LuaError> {
        match self.child(key)? {
            Some(array) => array.items(),
            None => Ok(Vec::new()),
        }
    }

    /// This table's own array part, in order.
    pub(crate) fn items<T: FromLua>(&self) -> Result<Vec<T>, LuaError> {
        let mut values = Vec::new();
        for index in 1..=self.table.raw_len() {
            let value = self
                .table
                .raw_get::<T>(index)
                .map_err(|cause| self.error_at(&self.item_path(index), cause))?;
            values.push(value);
        }
        Ok(values)
    }

    pub(crate) fn vec3_or_zero(&self, key: &str) -> Result<Vec3, LuaError> {
        match self.child(key)? {
            Some(axes) => axes.as_vec3(),
            None => Ok(Vec3::ZERO),
        }
    }

    /// `y` comes from `y_key`: scene tables write `{ x, z }`, region point arrays `{ x, y }`.
    pub(crate) fn vec2_or_zero(&self, key: &str, y_key: &str) -> Result<Vec2, LuaError> {
        match self.child(key)? {
            Some(axes) => axes.as_vec2(y_key),
            None => Ok(Vec2::default()),
        }
    }

    pub(crate) fn as_vec3(&self) -> Result<Vec3, LuaError> {
        Ok(Vec3::new(self.axis("x")?, self.axis("y")?, self.axis("z")?))
    }

    pub(crate) fn as_vec2(&self, y_key: &str) -> Result<Vec2, LuaError> {
        Ok(Vec2::new(self.axis("x")?, self.axis(y_key)?))
    }

    pub(crate) fn error(&self, key: &str, message: impl Display) -> LuaError {
        self.error_at(&self.field_path(key), message)
    }

    fn axis(&self, key: &str) -> Result<f32, LuaError> {
        Ok(self.opt(key)?.unwrap_or(0.0))
    }

    fn error_at(&self, field: &str, message: impl Display) -> LuaError {
        LuaError::Extract {
            path: self.chunk.to_string(),
            field: field.to_owned(),
            message: message.to_string(),
        }
    }

    fn field_path(&self, key: &str) -> String {
        if self.field.is_empty() {
            key.to_owned()
        } else {
            format!("{}.{key}", self.field)
        }
    }

    /// 1-based, as the script author counts.
    fn item_path(&self, index: usize) -> String {
        format!("{}[{index}]", self.field)
    }
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum MemberKey {
    Index(i64),
    Name(String),
}
