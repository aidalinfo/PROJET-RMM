//! Pagination systématique (§7.2) : aucune liste n'est rendue sans borne.

/// Taille maximale d'une page.
pub const MAX_PAGE_SIZE: u32 = 200;
/// Taille d'une page par défaut.
pub const DEFAULT_PAGE_SIZE: u32 = 50;

/// Page demandée. La taille est ramenée dans `1..=MAX_PAGE_SIZE`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageRequest {
    limit: u32,
    offset: u64,
}

impl PageRequest {
    pub fn new(limit: u32, offset: u64) -> Self {
        Self {
            limit: limit.clamp(1, MAX_PAGE_SIZE),
            offset,
        }
    }

    pub fn first(limit: u32) -> Self {
        Self::new(limit, 0)
    }

    pub fn limit(&self) -> u32 {
        self.limit
    }

    pub fn offset(&self) -> u64 {
        self.offset
    }

    /// `LIMIT` à passer à la requête : une ligne de plus pour savoir s'il reste une page.
    pub(crate) fn sql_limit(&self) -> i64 {
        i64::from(self.limit) + 1
    }

    pub(crate) fn sql_offset(&self) -> i64 {
        i64::try_from(self.offset).unwrap_or(i64::MAX)
    }

    pub(crate) fn into_page<T>(self, mut rows: Vec<T>) -> Page<T> {
        let limit = self.limit as usize;
        let next_offset = if rows.len() > limit {
            rows.truncate(limit);
            Some(self.offset + u64::from(self.limit))
        } else {
            None
        };
        Page {
            items: rows,
            next_offset,
        }
    }
}

impl Default for PageRequest {
    fn default() -> Self {
        Self::first(DEFAULT_PAGE_SIZE)
    }
}

/// Une page de résultats. `next_offset` est présent s'il reste des éléments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page<T> {
    pub items: Vec<T>,
    pub next_offset: Option<u64>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_taille_de_page_est_bornee() {
        assert_eq!(PageRequest::new(0, 0).limit(), 1);
        assert_eq!(PageRequest::new(10_000, 0).limit(), MAX_PAGE_SIZE);
    }

    #[test]
    fn la_ligne_en_trop_signale_la_page_suivante() {
        let req = PageRequest::new(2, 4);
        assert_eq!(req.sql_limit(), 3);
        let page = req.into_page(vec![1, 2, 3]);
        assert_eq!(page.items, vec![1, 2]);
        assert_eq!(page.next_offset, Some(6));
        assert_eq!(req.into_page(vec![1, 2]).next_offset, None);
    }
}
