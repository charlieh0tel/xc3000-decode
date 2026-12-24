//! A function table as a Boolean equation in XACT's notation: `~` not,
//! `*` and, `+` or.

/// A product of some of a table's inputs: `care` has a one for each input
/// in it, and `value` the sense of each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Product {
    care: usize,
    value: usize,
}

impl Product {
    fn covers(self, index: usize) -> bool {
        index & self.care == self.value
    }

    fn length(self) -> u32 {
        self.care.count_ones()
    }

    /// Short products before long, then by which inputs they have, in the
    /// inputs' order, then an input as it is before one inverted.
    fn order(self) -> (u32, Vec<u32>, Vec<bool>) {
        let places = (0..usize::BITS).filter(|&place| self.care >> place & 1 == 1);
        let inverted = places.clone().map(|place| self.value >> place & 1 == 0);
        (self.length(), places.clone().collect(), inverted.collect())
    }

    fn text(self, inputs: &[&str]) -> String {
        let terms: Vec<String> = inputs
            .iter()
            .enumerate()
            .filter(|&(place, _)| self.care >> place & 1 == 1)
            .map(|(place, name)| {
                format!(
                    "{}{name}",
                    if self.value >> place & 1 == 1 {
                        ""
                    } else {
                        "~"
                    }
                )
            })
            .collect();
        terms.join(" * ")
    }
}

/// Whether the table's value ever turns on the input at `place`.
pub(crate) fn depends_on(table: &[bool], place: usize) -> bool {
    (0..table.len()).any(|index| table[index] != table[index ^ 1 << place])
}

/// The table, entry `i` its value where input `j` is bit `j` of `i`, as a
/// sum of products: the fewest that will do, and of those the fewest
/// inputs in all.
pub(crate) fn equation(table: &[bool], inputs: &[&str]) -> String {
    let ones: Vec<usize> = (0..table.len()).filter(|&index| table[index]).collect();
    if ones.is_empty() {
        return "0".to_owned();
    }
    if ones.len() == table.len() {
        return "1".to_owned();
    }
    let mut primes = primes(table);
    primes.sort_by_cached_key(|product| product.order());
    let mut cover = Cover {
        primes: &primes,
        best: None,
    };
    cover.extend(&mut Vec::new(), &ones);
    let mut products = cover.best.unwrap_or_default();
    products.sort_by_cached_key(|product| product.order());
    let terms: Vec<String> = products
        .iter()
        .map(|product| product.text(inputs))
        .collect();
    terms.join(" + ")
}

/// A search of the sums of primes that cover a table's ones, for the
/// smallest.
struct Cover<'primes> {
    primes: &'primes [Product],
    best: Option<Vec<Product>>,
}

impl Cover<'_> {
    /// A sum's size: its products, then their inputs in all.
    fn size(products: &[Product]) -> (usize, u32) {
        let inputs = products.iter().map(|product| product.length()).sum();
        (products.len(), inputs)
    }

    /// Tries every way to cover the ones in `left` with more products.
    fn extend(&mut self, chosen: &mut Vec<Product>, left: &[usize]) {
        let is_beaten = |best: &Vec<Product>| {
            let more = usize::from(!left.is_empty());
            let (products, inputs) = Self::size(chosen);
            (products + more, inputs) >= Self::size(best)
        };
        if self.best.as_ref().is_some_and(is_beaten) {
            return;
        }
        // The one fewest primes cover: one of them must be chosen.
        let primes = self.primes;
        let covering = |index: usize| primes.iter().filter(move |prime| prime.covers(index));
        let Some(&hardest) = left.iter().min_by_key(|&&index| covering(index).count()) else {
            self.best = Some(chosen.clone());
            return;
        };
        for &prime in covering(hardest) {
            let rest: Vec<usize> = left
                .iter()
                .copied()
                .filter(|&index| !prime.covers(index))
                .collect();
            chosen.push(prime);
            self.extend(chosen, &rest);
            chosen.pop();
        }
    }
}

/// Every product that is one only where the table is, and that no shorter
/// such product covers.
fn primes(table: &[bool]) -> Vec<Product> {
    let mut implicants = Vec::new();
    for care in 0..table.len() {
        for value in (0..table.len()).filter(|value| value & !care == 0) {
            let product = Product { care, value };
            if (0..table.len())
                .filter(|&index| product.covers(index))
                .all(|index| table[index])
            {
                implicants.push(product);
            }
        }
    }
    let shorter = |product: &Product, other: &Product| {
        other.care != product.care
            && other.care & product.care == other.care
            && product.value & other.care == other.value
    };
    implicants
        .iter()
        .copied()
        .filter(|product| !implicants.iter().any(|other| shorter(product, other)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{depends_on, equation};

    fn table(function: impl Fn(usize) -> bool, inputs: u32) -> Vec<bool> {
        (0..1 << inputs).map(function).collect()
    }

    #[test]
    fn constants() {
        assert_eq!(equation(&[false; 16], &["A", "B", "C", "D"]), "0");
        assert_eq!(equation(&[true; 16], &["A", "B", "C", "D"]), "1");
    }

    #[test]
    fn products_and_sums() {
        let inputs = ["A", "B", "C", "D"];
        assert_eq!(equation(&table(|index| index & 1 == 0, 4), &inputs), "~A");
        assert_eq!(
            equation(&table(|index| index & 0b0110 == 0b0110, 4), &inputs),
            "B * C"
        );
        assert_eq!(
            equation(
                &table(|index| index & 1 == 1 || index & 0b1100 == 0b0100, 4),
                &inputs
            ),
            "A + C * ~D"
        );
    }

    #[test]
    fn no_product_is_to_spare() {
        // A multiplexer: B * C is a prime, but the other two cover it.
        let multiplexer = |index: usize| index >> (1 + (index & 1)) & 1 == 1;
        assert_eq!(
            equation(&table(multiplexer, 3), &["A", "B", "C"]),
            "~A * B + A * C"
        );
        let exclusive = |index: usize| index.count_ones() % 2 == 1;
        assert_eq!(
            equation(&table(exclusive, 2), &["A", "B"]),
            "A * ~B + ~A * B"
        );
    }

    #[test]
    fn every_table_of_three_inputs_reads_back() {
        for bits in 0..256_usize {
            let table = table(|index| bits >> index & 1 == 1, 3);
            let text = equation(&table, &["A", "B", "C"]);
            for (index, &want) in table.iter().enumerate() {
                let term = |term: &str| {
                    term.split(" * ").all(|factor| {
                        let (sense, name) = factor
                            .strip_prefix('~')
                            .map_or((true, factor), |name| (false, name));
                        match name {
                            "0" | "1" => name == "1",
                            _ => (index >> (name.as_bytes()[0] - b'A') & 1 == 1) == sense,
                        }
                    })
                };
                assert_eq!(text.split(" + ").any(term), want, "{text} at {index}");
            }
        }
    }

    #[test]
    fn dependence() {
        let table = table(|index| index & 0b100 != 0, 4);
        assert!(depends_on(&table, 2));
        assert!(!depends_on(&table, 0));
    }
}
