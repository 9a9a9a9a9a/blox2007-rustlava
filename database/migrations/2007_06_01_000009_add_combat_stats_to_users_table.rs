use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("users", |table| {
            table.big_integer("knockouts").default(0);
            table.big_integer("wipeouts").default(0);
        })
        .await
}
