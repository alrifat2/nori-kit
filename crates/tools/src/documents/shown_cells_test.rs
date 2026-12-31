use super::*;

#[test]
fn true_false_and_errors_become_text_and_other_cells_stay() {
    let same = r#"<c r="A1" s="1"><v>1</v></c><c r="B1" t="s"><v>0</v></c>"#;
    let sheet = format!(
        r#"{same}<c r="C1" t="b"><v>1</v></c><c t="b" s="2"><f>A1=2</f><v>0</v></c><c r="D1" t="e"><f>1/0</f><v>#DIV/0!</v></c>"#
    );
    assert_eq!(
        with_shown_cells(&sheet),
        format!(
            r#"{same}<c r="C1" t="str"><v>TRUE</v></c><c t="str" s="2"><f>A1=2</f><v>FALSE</v></c><c r="D1" t="str"><f>1/0</f><v>#DIV/0!</v></c>"#
        )
    );
}
