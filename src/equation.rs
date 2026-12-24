//! A function table as a Boolean equation in XACT's notation: `~` not,
//! `*` and, `+` or.

/// A product of some of a table's inputs: `care` has a one for each input
/// in it, and `value` the sense of each.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Product {
    care: usize,
    value: usize,
}

impl Product {
    fn covers(self, index: usize) -> bool {
        index & self.care == self.value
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
/// sum of products.
pub(crate) fn equation(table: &[bool], inputs: &[&str]) -> String {
    let ones: Vec<usize> = (0..table.len()).filter(|&index| table[index]).collect();
    if ones.is_empty() {
        return "0".to_owned();
    }
    if ones.len() == table.len() {
        return "1".to_owned();
    }
    let mut left = ones;
    let mut products: Vec<Product> = Vec::new();
    let primes = primes(table);
    while !left.is_empty() {
        let covered =
            |product: &Product| left.iter().filter(|&&index| product.covers(index)).count();
        let Some(&best) = primes.iter().max_by_key(|product| {
            (
                covered(product),
                usize::MAX - product.care.count_ones() as usize,
            )
        }) else {
            break;
        };
        left.retain(|&index| !best.covers(index));
        products.push(best);
    }
    products.sort_unstable();
    let terms: Vec<String> = products
        .iter()
        .map(|product| product.text(inputs))
        .collect();
    terms.join(" + ")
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
