use rmcp::ServiceExt;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    grinder::mcp::Grinder::new()
        .serve(rmcp::transport::stdio())
        .await?
        .waiting()
        .await?;
    Ok(())
}
