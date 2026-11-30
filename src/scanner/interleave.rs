//! Verzahnen (Duplex per zwei Durchgängen).
//!
//! Pass 1: Vorderseiten V1..Vn (Einzug einmal durch).
//! Pass 2: nach Umdrehen des Stapels scannt der Einzug die Rückseiten in
//!   umgekehrter Reihenfolge. Scan-Reihenfolge pass2 = Rn, Rn-1, ..., R1,
//!   wobei Ri = Rückseite von Vi. (Back-of-Vn zuerst.)
//!
//! Anforderung: Ausgabe V1, Rn, V2, Rn-1, ..., Vn, R1 (siehe MVP #3).
//! Hier sind R1..Rn die Rückseiten in *Scan-Reihenfolge* (R1=zuerst
//! gescannt=Rückseite von Vn; Rn=zuletzt=Rückseite von V1). Dann ist die
//! Paarung korrekt: V1<->Rn, V2<->Rn-1, ..., Vn<->R1.

/// Verzahnt aus Pass-1 (Vorderseiten V1..Vn) und Pass-2 (Rückseiten in
/// Scan-Reihenfolge, Rn..R1) -> V1, Rn, V2, Rn-1, ..., Vn, R1.
pub fn interleave<T: Clone>(fronts: &[T], backs_scanned: &[T]) -> Vec<T> {
    let mut out = Vec::with_capacity(fronts.len() + backs_scanned.len());
    let n = fronts.len().max(backs_scanned.len());
    for i in 0..n {
        if let Some(v) = fronts.get(i) {
            out.push(v.clone());
        }
        // Vi <-> Rückseite von Vi; in Scan-Reihenfolge ist die an Position n-1-i.
        if let Some(r) = backs_scanned
            .len()
            .checked_sub(1 + i)
            .and_then(|j| backs_scanned.get(j))
        {
            out.push(r.clone());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    // Vorderseiten V1,V2,V3. Pass2 nach Umdrehen scannt Rückseiten R3,R2,R1.
    // Rückseite von Vi = Ri. Erwartet: V1,R1,V2,R2,V3,R3.
    // Anforderungs-Notation mit Scan-Reihenfolge-Labels: V1,Rn,V2,Rn-1...
    #[test]
    fn interleaves_standard_duplex() {
        let fronts = vec!["V1", "V2", "V3"];
        // Pass2-Scan-Reihenfolge: Rückseite von V3, dann V2, dann V1.
        let backs_scanned = vec!["R3", "R2", "R1"];
        let got = interleave(&fronts, &backs_scanned);
        assert_eq!(got, vec!["V1", "R1", "V2", "R2", "V3", "R3"]);
    }

    #[test]
    fn handles_uneven_counts() {
        let fronts = vec!["V1", "V2"];
        let backs_scanned = vec!["R2", "R1"];
        let got = interleave(&fronts, &backs_scanned);
        assert_eq!(got, vec!["V1", "R1", "V2", "R2"]);
    }

    #[test]
    fn fewer_backs_never_duplicates_a_page() {
        let got = interleave(&["V1", "V2", "V3"], &["B1"]);
        assert_eq!(got, vec!["V1", "B1", "V2", "V3"]);
    }
}
