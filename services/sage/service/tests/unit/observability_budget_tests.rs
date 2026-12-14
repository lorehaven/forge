use quench_db::prelude::Db;
use sage_service::observability::budget::{Budgets, Refusal, record};

#[quench_test::test]
fn limits_come_from_the_default_and_the_named_entries() {
    let budgets = Budgets::parse("100", "ann=5, bob=0, nonsense", "code_assistant=9");
    assert_eq!(budgets.user_limit("ann"), Some(5));
    assert_eq!(budgets.user_limit("bob"), None, "0 lifts the default");
    assert_eq!(budgets.user_limit("carl"), Some(100));
    assert_eq!(budgets.user_limit(""), None);
    assert_eq!(budgets.profile_limit("code_assistant"), Some(9));
    assert_eq!(budgets.profile_limit("web_assistant"), None);
    assert_eq!(Budgets::parse("", "", "").user_limit("ann"), None);
}

/// Needs a Postgres with sage's migrations applied, in `SAGE_TEST_DATABASE_URL`.
#[quench_test::test]
async fn a_spent_budget_refuses_the_next_turn() {
    let Ok(url) = std::env::var("SAGE_TEST_DATABASE_URL") else {
        return;
    };
    let db = Db::connect(&url).await.expect("connect");
    let user = format!("budget-{}", quench_core::uuid::Uuid::new_v4().simple());
    let profile = format!("p-{user}");
    let budgets = Budgets::parse("100", "", &format!("{profile}=150"));

    assert_eq!(budgets.check(&db, &user, &profile).await, Ok(()));
    record(&db, &user, &profile, 60).await;
    assert_eq!(budgets.check(&db, &user, &profile).await, Ok(()));
    record(&db, &user, &profile, 40).await;
    assert_eq!(
        budgets.check(&db, &user, &profile).await,
        Err(Refusal::User)
    );

    // Someone else still has room of their own, until the profile's is gone.
    let other = format!("{user}-2");
    assert_eq!(budgets.check(&db, &other, &profile).await, Ok(()));
    record(&db, &other, &profile, 50).await;
    assert_eq!(
        budgets.check(&db, &other, &profile).await,
        Err(Refusal::Profile)
    );
}
